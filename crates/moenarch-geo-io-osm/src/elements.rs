//! OSM elements as the file has them: ways keep their node ids and relations their members.

use std::collections::HashSet;
use std::io::Cursor;

use geo_core::Result;
use osmpbfreader::{OsmId, OsmObj, OsmPbfReader};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use crate::compiled_filter::CompiledOsmFilter;
use crate::index::StoredCoordinate;
use crate::model::{OsmElementKind, OsmTags};
use crate::spec::{OsmFilterRules, OsmFilterSpec};
use crate::{invalid_argument, source_error};

#[derive(Debug, Clone)]
/// Options for reading OSM elements from the bytes of an `.osm.pbf` or `.osm` (XML) file.
pub struct ReadOsmOptions<'a> {
    /// File contents. The format is recognised from them.
    pub input: &'a [u8],
    /// Rules that decide which elements are kept.
    pub filter: OsmFilterRules,
    /// Largest number of elements to keep. Reading fails as soon as there are more.
    pub max_elements: usize,
}

#[derive(Debug, Clone, PartialEq)]
/// OSM node.
pub struct OsmNode {
    /// OSM numeric id.
    pub id: i64,
    /// Position.
    pub coordinate: StoredCoordinate,
    /// OSM tags.
    pub tags: OsmTags,
}

#[derive(Debug, Clone, PartialEq)]
/// OSM way with the ids of its nodes. Ways that share an id meet in that node.
pub struct OsmWay {
    /// OSM numeric id.
    pub id: i64,
    /// OSM tags.
    pub tags: OsmTags,
    /// Node ids in the order of the way. A clipped extract may lack some of the nodes.
    pub nodes: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// Member of an OSM relation.
pub struct OsmMember {
    /// Kind of the member.
    pub kind: OsmElementKind,
    /// OSM numeric id of the member.
    pub id: i64,
    /// Role, empty when none is given.
    pub role: String,
}

#[derive(Debug, Clone, PartialEq)]
/// OSM relation with its members.
pub struct OsmRelation {
    /// OSM numeric id.
    pub id: i64,
    /// OSM tags.
    pub tags: OsmTags,
    /// Members in the order of the relation.
    pub members: Vec<OsmMember>,
}

#[derive(Debug, Clone, Default, PartialEq)]
/// OSM elements, each kind in the order of its ids.
pub struct OsmElements {
    /// Nodes that match the filter or belong to a way in `ways`.
    pub nodes: Vec<OsmNode>,
    /// Ways that match the filter.
    pub ways: Vec<OsmWay>,
    /// Relations that match the filter. The `bbox` of the filter does not apply to them.
    pub relations: Vec<OsmRelation>,
}

/// Reads OSM elements without resolving them to geometries.
///
/// The input is read twice, ways and relations first, so that of the nodes only the wanted ones are
/// ever held in memory.
pub fn read_osm_elements(options: ReadOsmOptions<'_>) -> Result<OsmElements> {
    let compiled = CompiledOsmFilter::compile(&OsmFilterSpec {
        filter: options.filter,
        ..OsmFilterSpec::default()
    })?;
    let input = options.input;
    let limit = Limit(options.max_elements);
    let mut elements = OsmElements::default();
    let mut wanted = HashSet::new();

    for_each_element(input, false, |element| {
        match element {
            Element::Way(way) if compiled.matches_way_tags(&way.tags) => {
                wanted.extend(way.nodes.iter().copied());
                elements.ways.push(way);
            }
            Element::Relation(relation) if compiled.matches_relation_tags(&relation.tags) => {
                elements.relations.push(relation);
            }
            _ => return Ok(()),
        }
        limit.check(elements.ways.len() + elements.relations.len())
    })?;

    for_each_element(input, true, |element| {
        let Element::Node(node) = element else {
            return Ok(());
        };
        if !wanted.contains(&node.id) {
            if !compiled.matches_node_tags(&node.tags) {
                return Ok(());
            }
            if !compiled.matches_node_bbox(node.coordinate.to_coordinate()?) {
                return Ok(());
            }
        }
        elements.nodes.push(node);
        limit.check(elements.nodes.len() + elements.ways.len() + elements.relations.len())
    })?;

    elements.nodes.sort_by_key(|node| node.id);
    elements.nodes.dedup_by_key(|node| node.id);
    elements.ways.sort_by_key(|way| way.id);
    elements.ways.dedup_by_key(|way| way.id);
    elements.relations.sort_by_key(|relation| relation.id);
    elements.relations.dedup_by_key(|relation| relation.id);
    if compiled.has_bbox() {
        drop_ways_outside(&compiled, &mut elements)?;
    }
    Ok(elements)
}

/// Removes the ways without a node in the bounding box, and the nodes only they needed.
fn drop_ways_outside(compiled: &CompiledOsmFilter, elements: &mut OsmElements) -> Result<()> {
    let mut inside = HashSet::new();
    for node in &elements.nodes {
        if compiled.matches_node_bbox(node.coordinate.to_coordinate()?) {
            inside.insert(node.id);
        }
    }
    elements
        .ways
        .retain(|way| way.nodes.iter().any(|node| inside.contains(node)));
    let used: HashSet<i64> = elements
        .ways
        .iter()
        .flat_map(|way| way.nodes.iter().copied())
        .collect();
    elements.nodes.retain(|node| {
        used.contains(&node.id)
            || (inside.contains(&node.id) && compiled.matches_node_tags(&node.tags))
    });
    Ok(())
}

struct Limit(usize);

impl Limit {
    fn check(&self, count: usize) -> Result<()> {
        if count > self.0 {
            return Err(invalid_argument(format!(
                "the OSM input has more than {} matching elements",
                self.0
            )));
        }
        Ok(())
    }
}

enum Element {
    Node(OsmNode),
    Way(OsmWay),
    Relation(OsmRelation),
}

/// Calls `visit` for the nodes, or for the ways and relations, whichever the format.
fn for_each_element(
    input: &[u8],
    nodes: bool,
    visit: impl FnMut(Element) -> Result<()>,
) -> Result<()> {
    if is_xml(input) {
        for_each_xml(input, nodes, visit)
    } else {
        for_each_pbf(input, nodes, visit)
    }
}

fn is_xml(input: &[u8]) -> bool {
    let text = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
    text.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'<')
}

fn for_each_pbf(
    input: &[u8],
    nodes: bool,
    mut visit: impl FnMut(Element) -> Result<()>,
) -> Result<()> {
    let mut reader = OsmPbfReader::new(Cursor::new(input));
    for object in reader.iter() {
        let object =
            object.map_err(|source| source_error(format!("OSM PBF parsing failed: {source}")))?;
        let element = match object {
            OsmObj::Node(node) if nodes => Element::Node(OsmNode {
                id: node.id.0,
                coordinate: StoredCoordinate::new(node.decimicro_lon, node.decimicro_lat),
                tags: collect_tags(&node.tags),
            }),
            OsmObj::Way(way) if !nodes => Element::Way(OsmWay {
                id: way.id.0,
                tags: collect_tags(&way.tags),
                nodes: way.nodes.iter().map(|node| node.0).collect(),
            }),
            OsmObj::Relation(relation) if !nodes => Element::Relation(OsmRelation {
                id: relation.id.0,
                tags: collect_tags(&relation.tags),
                members: relation
                    .refs
                    .iter()
                    .map(|member| {
                        let (kind, id) = match member.member {
                            OsmId::Node(id) => (OsmElementKind::Node, id.0),
                            OsmId::Way(id) => (OsmElementKind::Way, id.0),
                            OsmId::Relation(id) => (OsmElementKind::Relation, id.0),
                        };
                        OsmMember {
                            kind,
                            id,
                            role: member.role.to_string(),
                        }
                    })
                    .collect(),
            }),
            _ => continue,
        };
        visit(element)?;
    }
    Ok(())
}

fn collect_tags(tags: &osmpbfreader::Tags) -> OsmTags {
    tags.iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

fn xml_error(position: u64, problem: impl std::fmt::Display) -> geo_core::GeoError {
    source_error(format!(
        "OSM XML parsing failed at byte {position}: {problem}"
    ))
}

/// Reads OSM XML, API version 0.6, as the OSM website exports it. Elements an editor marked as
/// deleted are left out.
fn for_each_xml(
    input: &[u8],
    nodes: bool,
    mut visit: impl FnMut(Element) -> Result<()>,
) -> Result<()> {
    let mut reader = Reader::from_reader(input);
    let mut current: Option<Element> = None;
    let mut depth = 0_usize;
    let mut has_root = false;
    loop {
        let position = reader.buffer_position();
        let event = reader
            .read_event()
            .map_err(|source| xml_error(position, source))?;
        let (start, is_empty) = match &event {
            Event::Start(start) => (start, false),
            Event::Empty(start) => (start, true),
            Event::End(_) => {
                depth -= 1;
                if depth == 1 {
                    if let Some(element) = current.take() {
                        visit(element)?;
                    }
                }
                continue;
            }
            Event::Eof => break,
            _ => continue,
        };
        match depth {
            0 => {
                if start.name().as_ref() != "osm" {
                    return Err(xml_error(position, "the root element is not <osm>"));
                }
                has_root = true;
            }
            1 => {
                current = open_element(start, nodes).map_err(|text| xml_error(position, text))?;
                if is_empty {
                    if let Some(element) = current.take() {
                        visit(element)?;
                    }
                }
            }
            2 => {
                if let Some(element) = &mut current {
                    add_child(element, start).map_err(|text| xml_error(position, text))?;
                }
            }
            _ => {}
        }
        if !is_empty {
            depth += 1;
        }
    }
    if !has_root || depth != 0 {
        return Err(xml_error(input.len() as u64, "the file ends too early"));
    }
    Ok(())
}

fn open_element(
    start: &BytesStart<'_>,
    nodes: bool,
) -> std::result::Result<Option<Element>, String> {
    let name = start.name();
    let is_wanted = match name.as_ref() {
        "node" => nodes,
        "way" | "relation" => !nodes,
        _ => false,
    };
    if !is_wanted
        || attribute(start, "visible")?.as_deref() == Some("false")
        || attribute(start, "action")?.as_deref() == Some("delete")
    {
        return Ok(None);
    }
    let id = number(start, "id")?;
    let tags = OsmTags::new();
    Ok(Some(match name.as_ref() {
        "node" => {
            let (lon, lat): (f64, f64) = (number(start, "lon")?, number(start, "lat")?);
            if !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
                return Err(format!("node {id} lies outside the world"));
            }
            Element::Node(OsmNode {
                id,
                coordinate: StoredCoordinate::from_degrees(lon, lat),
                tags,
            })
        }
        "way" => Element::Way(OsmWay {
            id,
            tags,
            nodes: Vec::new(),
        }),
        _ => Element::Relation(OsmRelation {
            id,
            tags,
            members: Vec::new(),
        }),
    }))
}

fn add_child(element: &mut Element, child: &BytesStart<'_>) -> std::result::Result<(), String> {
    match (child.name().as_ref(), element) {
        (
            "tag",
            Element::Node(OsmNode { tags, .. })
            | Element::Way(OsmWay { tags, .. })
            | Element::Relation(OsmRelation { tags, .. }),
        ) => {
            tags.insert(required(child, "k")?, required(child, "v")?);
        }
        ("nd", Element::Way(way)) => way.nodes.push(number(child, "ref")?),
        ("member", Element::Relation(relation)) => {
            let kind = match required(child, "type")?.as_str() {
                "node" => OsmElementKind::Node,
                "way" => OsmElementKind::Way,
                "relation" => OsmElementKind::Relation,
                other => return Err(format!("unknown member type `{other}`")),
            };
            relation.members.push(OsmMember {
                kind,
                id: number(child, "ref")?,
                role: attribute(child, "role")?.unwrap_or_default(),
            });
        }
        _ => {}
    }
    Ok(())
}

fn attribute(start: &BytesStart<'_>, key: &str) -> std::result::Result<Option<String>, String> {
    let Some(attribute) = start
        .try_get_attribute(key)
        .map_err(|source| source.to_string())?
    else {
        return Ok(None);
    };
    let value =
        quick_xml::escape::unescape(&attribute.value).map_err(|source| source.to_string())?;
    Ok(Some(value.into_owned()))
}

fn required(start: &BytesStart<'_>, key: &str) -> std::result::Result<String, String> {
    attribute(start, key)?.ok_or_else(|| format!("<{}> has no `{key}`", start.name().as_ref()))
}

fn number<T: std::str::FromStr>(
    start: &BytesStart<'_>,
    key: &str,
) -> std::result::Result<T, String> {
    let value = required(start, key)?;
    value
        .parse()
        .map_err(|_| format!("`{key}` is not a number: `{value}`"))
}

#[cfg(test)]
mod tests {
    use osmpbfreader::osmformat::{self, relation::MemberType};
    use protobuf::Message;

    use super::*;
    use crate::filter::tests::{synthetic_pbf_bytes, write_raw_blob};
    use crate::spec::{OsmElementType, OsmIncludeRules, OsmTagCondition};

    const TOWN: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<osm version="0.6" generator="test">
 <bounds minlat="48.0" minlon="8.0" maxlat="48.1" maxlon="8.1"/>
 <node id="3" lat="48.02" lon="8.02"/>
 <node id="1" lat="48.0" lon="8.0"/>
 <node id="2" lat="48.01" lon="8.01"><tag k="highway" v="traffic_signals"/></node>
 <node id="9" lat="48.05" lon="8.05"><tag k="amenity" v="cafe"/></node>
 <node id="4" lat="48.03" lon="8.03" visible="false"/>
 <way id="11"><nd ref="3"/><nd ref="2"/><nd ref="4"/><tag k="highway" v="service"/></way>
 <way id="10"><nd ref="1"/><nd ref="2"/>
  <tag k="highway" v="primary"/><tag k="name" v="M&#252;hle &amp; Markt"/></way>
 <way id="12"><nd ref="1"/><nd ref="3"/><tag k="building" v="yes"/></way>
 <relation id="20"><member type="way" ref="10" role="from"/><member type="node" ref="2" role="via"/>
  <member type="way" ref="11" role="to"/><tag k="restriction" v="no_left_turn"/></relation>
</osm>"#;

    fn having(key: &str) -> OsmFilterRules {
        let condition = |key: &str| OsmTagCondition {
            key: key.into(),
            exists: Some(true),
            value: None,
            values: None,
            regex: None,
            negate: false,
        };
        OsmFilterRules {
            types: Some(vec![
                OsmElementType::Node,
                OsmElementType::Way,
                OsmElementType::Relation,
            ]),
            include: Some(OsmIncludeRules {
                any: vec![condition(key), condition("restriction")],
                all: Vec::new(),
            }),
            ..OsmFilterRules::default()
        }
    }

    fn read(input: &[u8], filter: OsmFilterRules, max_elements: usize) -> Result<OsmElements> {
        read_osm_elements(ReadOsmOptions {
            input,
            filter,
            max_elements,
        })
    }

    fn ids(elements: &OsmElements) -> (Vec<i64>, Vec<i64>, Vec<i64>) {
        (
            elements.nodes.iter().map(|node| node.id).collect(),
            elements.ways.iter().map(|way| way.id).collect(),
            elements.relations.iter().map(|one| one.id).collect(),
        )
    }

    #[test]
    fn ways_that_meet_share_a_node_id() {
        let town = read(TOWN.as_bytes(), having("highway"), 100).unwrap();

        assert_eq!(ids(&town), (vec![1, 2, 3], vec![10, 11], vec![20]));
        assert_eq!(town.ways[0].nodes, [1, 2]);
        assert_eq!(town.ways[1].nodes, [3, 2, 4]);
        assert_eq!(town.ways[0].tags["name"], "Mühle & Markt");
        assert_eq!(town.nodes[1].tags["highway"], "traffic_signals");
        assert_eq!(
            town.nodes[1].coordinate,
            StoredCoordinate::new(80_100_000, 480_100_000)
        );
        assert_eq!(
            town.relations[0].members[1],
            OsmMember {
                kind: OsmElementKind::Node,
                id: 2,
                role: "via".into()
            }
        );
    }

    /// The PBF file the filter is tested with, and a turn restriction.
    fn pbf() -> Vec<u8> {
        let mut table = osmformat::StringTable::new();
        for value in ["", "restriction", "no_u_turn", "from", "via"] {
            table.s.push(value.as_bytes().to_vec());
        }
        let mut relation = osmformat::Relation::new();
        relation.set_id(20);
        relation.keys = vec![1];
        relation.vals = vec![2];
        relation.roles_sid = vec![3, 4];
        // Each id as the difference to the one before.
        relation.memids = vec![10, -8];
        relation.types = vec![MemberType::WAY.into(), MemberType::NODE.into()];
        let mut group = osmformat::PrimitiveGroup::new();
        group.relations.push(relation);
        let mut block = osmformat::PrimitiveBlock::new();
        block.stringtable = protobuf::MessageField::some(table);
        block.primitivegroup.push(group);
        let mut bytes = synthetic_pbf_bytes();
        write_raw_blob(&mut bytes, "OSMData", block.write_to_bytes().unwrap());
        bytes
    }

    #[test]
    fn pbf_gives_the_same_elements() {
        let town = read(&pbf(), having("highway"), 100).unwrap();

        assert_eq!(ids(&town), (vec![1, 2, 3], vec![10], vec![20]));
        assert_eq!(town.ways[0].nodes, [1, 2, 3]);
        assert_eq!(town.ways[0].tags["name"], "Synthetic Road");
        assert_eq!(
            town.nodes[1].coordinate,
            StoredCoordinate::new(80_001_000, 480_001_000)
        );
        let members = &town.relations[0].members;
        assert_eq!((members[0].kind, members[0].id), (OsmElementKind::Way, 10));
        assert_eq!((members[1].kind, members[1].id), (OsmElementKind::Node, 2));
        assert_eq!(members[1].role, "via");
    }

    #[test]
    fn stops_at_the_limit() {
        assert!(read(TOWN.as_bytes(), having("highway"), 6).is_ok());
        let error = read(TOWN.as_bytes(), having("highway"), 5).unwrap_err();
        assert!(error.to_string().contains("more than 5"), "{error}");
    }

    #[test]
    fn bbox_drops_ways_outside_and_their_nodes() {
        let filter = OsmFilterRules {
            bbox: Some([7.99, 47.99, 8.005, 48.005]),
            ..having("highway")
        };
        let town = read(TOWN.as_bytes(), filter, 100).unwrap();
        assert_eq!(ids(&town), (vec![1, 2], vec![10], vec![20]));
    }

    #[test]
    fn broken_input_is_an_error() {
        for input in [
            &b"<html><body/></html>"[..],
            b"<osm><node id='1' lat='1' lon='2'/>",
            b"<osm><node id='x' lat='1' lon='2'/></osm>",
            b"<osm><node id='1' lat='99' lon='2'/></osm>",
            b"<!-- nothing -->",
            b"not a map at all",
        ] {
            assert!(read(input, OsmFilterRules::default(), 10).is_err());
        }
    }
}

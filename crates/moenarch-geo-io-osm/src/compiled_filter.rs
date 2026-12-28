//! Filter specs compiled into predicates over tags, coordinates and geometries.

use std::collections::HashSet;

use geo_core::{BBox, Coordinate, Geometry, Result};
use regex::Regex;

use crate::invalid_argument;
use crate::model::OsmTags;
use crate::spec::{
    validate_unique_types, OsmElementType, OsmFilterSpec, OsmGeometryMode, OsmIncludeRules,
    OsmTagCondition,
};

#[derive(Debug)]
/// Compiled OSM filter predicates.
pub struct CompiledOsmFilter {
    types: HashSet<OsmElementType>,
    bbox: Option<BBox>,
    include_any: Vec<CompiledCondition>,
    include_all: Vec<CompiledCondition>,
    exclude: Vec<CompiledCondition>,
    /// Way geometry mode.
    pub geometry_mode: OsmGeometryMode,
}

impl CompiledOsmFilter {
    /// Compiles a filter spec.
    pub fn compile(spec: &OsmFilterSpec) -> Result<Self> {
        spec.validate()?;
        let raw_types = spec
            .filter
            .types
            .clone()
            .unwrap_or_else(|| vec![OsmElementType::Node, OsmElementType::Way]);
        validate_unique_types(&raw_types)?;
        let types = raw_types.into_iter().collect();
        let OsmIncludeRules { any, all } = spec.filter.include.clone().unwrap_or_default();
        let bbox = spec.filter.bbox.map(BBox::new).transpose()?;

        Ok(Self {
            types,
            bbox,
            include_any: compile_conditions(&any)?,
            include_all: compile_conditions(&all)?,
            exclude: compile_conditions(&spec.filter.exclude)?,
            geometry_mode: spec.output.geometry,
        })
    }

    /// Returns true when this filter includes an element type.
    pub fn includes_type(&self, element_type: OsmElementType) -> bool {
        self.types.contains(&element_type)
    }

    /// Returns true when a node matches all filters.
    pub fn matches_node(&self, tags: &OsmTags, coordinate: Coordinate) -> bool {
        self.types.contains(&OsmElementType::Node)
            && self.matches_node_tags(tags)
            && self.matches_node_bbox(coordinate)
    }

    pub(crate) fn matches_node_tags(&self, tags: &OsmTags) -> bool {
        self.types.contains(&OsmElementType::Node) && self.matches_tags(tags)
    }

    pub(crate) fn matches_node_bbox(&self, coordinate: Coordinate) -> bool {
        self.bbox
            .map(|bbox| bbox.contains(coordinate))
            .unwrap_or(true)
    }

    pub(crate) fn has_bbox(&self) -> bool {
        self.bbox.is_some()
    }

    pub(crate) fn matches_way_tags(&self, tags: &OsmTags) -> bool {
        self.types.contains(&OsmElementType::Way) && self.matches_tags(tags)
    }

    /// Returns true when a way matches all filters.
    pub fn matches_way(&self, tags: &OsmTags, coordinates: &[Coordinate]) -> bool {
        self.matches_way_tags(tags)
            && self
                .bbox
                .map(|bbox| {
                    coordinates
                        .iter()
                        .copied()
                        .any(|coordinate| bbox.contains(coordinate))
                })
                .unwrap_or(true)
    }

    pub(crate) fn matches_relation_tags(&self, tags: &OsmTags) -> bool {
        self.types.contains(&OsmElementType::Relation) && self.matches_tags(tags)
    }

    pub(crate) fn matches_relation_geometry(&self, geometry: &Geometry) -> bool {
        self.types.contains(&OsmElementType::Relation)
            && self
                .bbox
                .map(|bbox| bbox.intersects_geometry(geometry))
                .unwrap_or(true)
    }

    fn matches_tags(&self, tags: &OsmTags) -> bool {
        if self.exclude.iter().any(|condition| condition.matches(tags)) {
            return false;
        }
        if !self.include_any.is_empty()
            && !self
                .include_any
                .iter()
                .any(|condition| condition.matches(tags))
        {
            return false;
        }
        self.include_all
            .iter()
            .all(|condition| condition.matches(tags))
    }
}

fn compile_conditions(conditions: &[OsmTagCondition]) -> Result<Vec<CompiledCondition>> {
    conditions.iter().map(CompiledCondition::compile).collect()
}

#[derive(Debug)]
/// Compiled tag condition.
pub struct CompiledCondition {
    key: String,
    operator: ConditionOperator,
    negate: bool,
}

impl CompiledCondition {
    /// Compiles a tag condition.
    pub fn compile(condition: &OsmTagCondition) -> Result<Self> {
        condition.validate()?;
        let operator = if let Some(exists) = condition.exists {
            ConditionOperator::Exists(exists)
        } else if let Some(value) = &condition.value {
            ConditionOperator::Value(value.clone())
        } else if let Some(values) = &condition.values {
            ConditionOperator::Values(values.iter().cloned().collect())
        } else if let Some(pattern) = &condition.regex {
            ConditionOperator::Regex(Regex::new(pattern).map_err(|source| {
                invalid_argument(format!("regex `{pattern}` is invalid: {source}"))
            })?)
        } else {
            return Err(invalid_argument(format!(
                "condition for key `{}` is missing an operator",
                condition.key
            )));
        };
        Ok(Self {
            key: condition.key.clone(),
            operator,
            negate: condition.negate,
        })
    }

    /// Returns true when this condition matches the tag map.
    pub fn matches(&self, tags: &OsmTags) -> bool {
        let value = tags.get(&self.key);
        let matched = match &self.operator {
            ConditionOperator::Exists(expected) => value.is_some() == *expected,
            ConditionOperator::Value(expected) => value == Some(expected),
            ConditionOperator::Values(expected) => {
                value.map(|value| expected.contains(value)).unwrap_or(false)
            }
            ConditionOperator::Regex(regex) => {
                value.map(|value| regex.is_match(value)).unwrap_or(false)
            }
        };
        if self.negate {
            !matched
        } else {
            matched
        }
    }
}

#[derive(Debug)]
enum ConditionOperator {
    Exists(bool),
    Value(String),
    Values(HashSet<String>),
    Regex(Regex),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(values: &[(&str, &str)]) -> OsmTags {
        values
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn condition_matches_values_and_negation() {
        let condition = CompiledCondition::compile(&OsmTagCondition {
            key: "amenity".to_owned(),
            exists: None,
            value: None,
            values: Some(vec!["school".to_owned(), "hospital".to_owned()]),
            regex: None,
            negate: false,
        })
        .unwrap();
        assert!(condition.matches(&tags(&[("amenity", "school")])));
        assert!(!condition.matches(&tags(&[("amenity", "cafe")])));

        let condition = CompiledCondition::compile(&OsmTagCondition {
            key: "access".to_owned(),
            exists: None,
            value: Some("private".to_owned()),
            values: None,
            regex: None,
            negate: true,
        })
        .unwrap();
        assert!(!condition.matches(&tags(&[("access", "private")])));
        assert!(condition.matches(&tags(&[("access", "yes")])));
    }
}

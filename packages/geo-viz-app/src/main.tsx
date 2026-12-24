import * as wasm from "@moenarch/geo-viz-wasm";
import { mountWorkbench } from "@moenarch/geo-surface-workbench";

const viewport = { bounds: [7.0, 48.0, 10.0, 51.0], zoom: 8 };

mountWorkbench({
  title: "Geo Visualization",
  library: "moenarch-geo-viz",
  wasm,
  operations: {
    "geoViz.aggregateViewport": {
      points: [{ id: "a", longitude: 8.0, latitude: 49.0, metrics: { weight: 2 } }],
      query: viewport,
    },
    "geoViz.heatViewport": {
      points: [{ id: "a", longitude: 8.0, latitude: 49.0, metrics: { weight: 2 } }],
      query: viewport,
    },
    "geoViz.geoJsonViewport": {
      geoJson: {
        type: "FeatureCollection",
        features: [{ type: "Feature", properties: { name: "A" }, geometry: { type: "Point", coordinates: [8.0, 49.0] } }],
      },
      query: viewport,
    },
    "geoViz.flowViewport": {
      flows: [{ from: [8.0, 49.0], to: [9.0, 50.0], metrics: { weight: 2 } }],
      query: viewport,
    },
    "geoViz.scalarFieldGrid": {
      points: [{ id: "a", longitude: 8.0, latitude: 49.0, metrics: { value: 2 } }],
      options: { domainBounds: [7.0, 48.0, 9.0, 50.0], fieldColumns: 4, fieldRows: 2 },
    },
    "geoViz.resampleGeometry": {
      coordinates: [0.0, 0.0, 10.0, 0.0],
      coordinateCount: 3,
      closed: false,
    },
    describe: {
      includeOperations: true,
    },
  },
});

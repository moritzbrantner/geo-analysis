import * as wasm from "@moenarch/geo-clustering-wasm";
import { mountWorkbench } from "@moenarch/geo-surface-workbench";

mountWorkbench({
  title: "Geo Clustering",
  library: "moenarch-geo-clustering",
  wasm,
  operations: {
    "geoCluster.viewport": {
      points: [
        { id: "a", longitude: 13.0, latitude: 52.0, properties: { kind: "station" } },
        { id: "b", longitude: 13.0001, latitude: 52.0001, properties: { kind: "station" } },
      ],
      bounds: [12.0, 51.0, 14.0, 53.0],
      zoom: 1,
    },
    "geoCluster.bounds": {
      points: [
        { id: "a", longitude: 13.0, latitude: 52.0, properties: {} },
        { id: "b", longitude: 14.0, latitude: 53.0, properties: {} },
      ],
    },
    describe: {
      includeOperations: true,
    },
  },
});

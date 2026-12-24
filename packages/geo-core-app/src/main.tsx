import * as wasm from "@moenarch/geo-core-wasm";
import { mountWorkbench } from "@moenarch/geo-surface-workbench";

mountWorkbench({
  title: "Geo Core",
  library: "moenarch-geo-core",
  wasm,
  operations: {
    "geo.distance": {
      from: [8.0, 49.0],
      to: [9.0, 49.0],
      mode: "haversine",
    },
    "geo.bounds": {
      geometry: {
        type: "LineString",
        coordinates: [
          [8.0, 49.0],
          [9.0, 50.0],
        ],
      },
    },
    describe: {
      includeOperations: true,
    },
  },
});

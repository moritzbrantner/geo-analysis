import * as wasm from "@moenarch/geo-io-osm-wasm";
import { mountWorkbench } from "@moenarch/geo-surface-workbench";

mountWorkbench({
  title: "OSM I/O",
  library: "moenarch-geo-io-osm",
  wasm,
  operations: {
    "osm.filterPbfBase64": {
      pbfBase64: "",
      spec: {
        filter: {
          types: ["node"],
        },
      },
    },
    "osm.filterSummary": {
      spec: {
        filter: {
          bbox: [8.5, 48.8, 9.3, 49.2],
        },
      },
    },
    "osm.validateSpec": {
      spec: {
        filter: {
          types: ["node", "way"],
        },
      },
    },
    describe: {
      includeOperations: true,
    },
  },
});

import * as wasm from "@moenarch/geo-io-geojson-wasm";
import { mountWorkbench } from "@moenarch/geo-surface-workbench";

mountWorkbench({
  title: "GeoJSON I/O",
  library: "moenarch-geo-io-geojson",
  wasm,
  initialOperation: "geoJson.bounds",
  operations: {
    "geoJson.toGeoJson": {
      geometry: {
        type: "Point",
        coordinates: [8.0, 49.0],
      },
    },
    "geoJson.bounds": {
      geoJson: {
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

let wasmModulePromise;

export async function init() {
  wasmModulePromise ??= import("./pkg/geo_io_geojson_wasm.js").then(async (module) => {
    if (typeof module.default === "function") {
      await module.default();
    }
    return module;
  });
  return wasmModulePromise;
}

export async function packageSurface() {
  const module = await init();
  return module.packageSurface();
}

export async function runOperation(request) {
  const module = await init();
  return module.runOperation(request);
}

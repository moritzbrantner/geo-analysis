import { fileURLToPath } from "node:url";

import react from "@vitejs/plugin-react";
import autoprefixer from "autoprefixer";
import tailwindcss from "tailwindcss";
import { defineConfig, type Plugin } from "vite";

/** Without its WASM file an app builds and loads, but none of its operations work. */
function requireWasmFile(wasmPackage: string): Plugin {
  return {
    name: "require-wasm-file",
    generateBundle(_, bundle) {
      if (!Object.keys(bundle).some((file) => file.endsWith(".wasm"))) {
        this.error(`The build contains no WASM file from ${wasmPackage}.`);
      }
    },
  };
}

/** Vite configuration of an app that shows the workbench for one WASM package. */
export function workbenchAppConfig(wasmPackage: string) {
  return defineConfig({
    css: {
      postcss: {
        plugins: [
          tailwindcss({ content: [fileURLToPath(new URL("./src/**/*.tsx", import.meta.url))] }),
          autoprefixer(),
        ],
      },
    },
    optimizeDeps: {
      exclude: [wasmPackage],
    },
    plugins: [react(), requireWasmFile(wasmPackage)],
  });
}

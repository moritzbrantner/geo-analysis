import { fileURLToPath } from "node:url";

import react from "@vitejs/plugin-react";
import autoprefixer from "autoprefixer";
import tailwindcss from "tailwindcss";
import { defineConfig } from "vite";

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
    plugins: [react()],
  });
}

# @moenarch/geo-surface-workbench

The page and the build configuration of every `packages/*-app`: pick an operation of a geo library, edit its JSON
input, run it in WebAssembly and read the result. The package is private and has no build step; the apps compile its
source.

An app consists of:

- `src/main.tsx`: calls `mountWorkbench` with the title, the WASM package and one example input per operation.
- `vite.config.ts`: calls `workbenchAppConfig` with the name of the WASM package.

## Running an app

Build the WASM package first, then start the app:

```bash
bun --filter @moenarch/geo-core-wasm build
bun --filter @moenarch/geo-core-app dev
```

`dev` and `preview` listen on localhost only. To open an app from another device, pass the address to listen on:

```bash
bun run --cwd packages/geo-core-app dev --host 0.0.0.0
```

import { defineConfig } from 'tsdown'
import { libraryBuild } from '../../scripts/build-config.ts'

// The workers are plain ESM loaded by URL from index.mjs, so they are built as
// separate untyped entries next to it. Both configs write into `dist` and may
// run concurrently, so neither cleans; the `build` script clears `dist` first.
export default [
  { ...libraryBuild({ entry: { index: 'src/index.ts' }, runtime: 'node' }), clean: false },
  defineConfig({
    entry: { 'worker-async': 'src/worker-async.mjs', 'worker-sync': 'src/worker-sync.mjs' },
    outDir: 'dist', format: ['esm'], platform: 'node', target: 'node22.12',
    dts: false, sourcemap: true, clean: false, treeshake: true,
    deps: { neverBundle: [/^node:/] },
  }),
]

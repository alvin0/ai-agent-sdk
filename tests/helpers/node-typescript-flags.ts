// Strip-only Node cannot load source with parameter properties or other runtime TS syntax.
const transformFlags = process.allowedNodeEnvironmentFlags.has('--experimental-transform-types')
  ? ['--experimental-transform-types']
  : ['--import', new URL('./transform-typescript.mjs', import.meta.url).href]

// Source imports in child processes bypass the installed npm entry point.
export const nodeTypeScriptFlags = [
  ...transformFlags, '--import', new URL('../support/rust-runtime/core-subprocess.mjs', import.meta.url).href,
]

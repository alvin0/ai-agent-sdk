// Strip-only Node cannot load source with parameter properties or other runtime TS syntax.
export const nodeTypeScriptFlags = process.allowedNodeEnvironmentFlags.has('--experimental-transform-types')
  ? ['--experimental-transform-types']
  : ['--import', new URL('./transform-typescript.mjs', import.meta.url).href]

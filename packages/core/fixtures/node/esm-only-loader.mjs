export function load(url, context, nextLoad) {
  if (url.endsWith('/dist-node/fallback.cjs')) {
    return { format: 'module', source: 'export {}', shortCircuit: true }
  }
  return nextLoad(url, context)
}

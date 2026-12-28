// Instrument only the dedicated WASM probe. WebAssembly exports are immutable,
// so let the synchronous wasm-bindgen loader see a wrapped export table.
export function countCrossings() {
  const calls = { toJs: 0, toRust: 0, glue: 0 }
  const glue = /^__wbindgen_(malloc|realloc|free|exn_store|start)|^__externref|closure_destroy/
  function wrap(table, direction) {
    const wrapped = {}
    for (const [name, value] of Object.entries(table)) {
      if (typeof value !== 'function') {
        wrapped[name] = value
        continue
      }
      const housekeeping = direction === 'toRust' && glue.test(name)
      wrapped[name] = (...args) => {
        calls[direction]++
        if (housekeeping) calls.glue++
        return value(...args)
      }
    }
    return wrapped
  }
  WebAssembly.Instance = new Proxy(WebAssembly.Instance, {
    construct(target, [module, imports]) {
      const wrapped = {}
      for (const [name, table] of Object.entries(imports ?? {})) wrapped[name] = wrap(table, 'toJs')
      const instance = new target(module, wrapped)
      return { exports: wrap(instance.exports, 'toRust') }
    },
  })
  return calls
}

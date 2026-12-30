export function installConsole(vm, port, { limit, dropped, projecting }) {
  let used = 0
  const log = vm.newFunction('__log', handle => {
    if (projecting()) return
    const value = JSON.parse(vm.getString(handle))
    if (typeof value !== 'string') throw new Error('invalid console message')
    const bytes = Buffer.byteLength(value)
    if (used + Math.max(1, bytes) > limit) {
      Atomics.add(dropped, 1, BigInt(bytes))
      Atomics.add(dropped, 0, 1n)
    } else {
      used += Math.max(1, bytes)
      port.postMessage({ type: 'log', value })
    }
  })
  vm.setProp(vm.global, '__log', log)
  log.dispose()
}

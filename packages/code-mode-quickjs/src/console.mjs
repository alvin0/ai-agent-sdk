export const CONSOLE_PRELUDE = `
const console = (() => {
  const stringify = JSON.stringify;
  const format = value => {
    if (typeof value === 'string') return value;
    try { const json = JSON.stringify(value); if (json !== undefined) return json; } catch {}
    try { return String(value); } catch { return '[unprintable]'; }
  };
  const log = prefix => (...args) => __log(stringify(prefix + args.map(format).join(' ')));
  return Object.freeze({ log: log(''), info: log(''), warn: log('warn: '), error: log('error: ') });
})();
`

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

import { expect, it, vi } from 'vitest'
// @ts-expect-error The Node workers load the console implementation directly as JavaScript.
import { installConsole } from '../../packages/code-mode-quickjs/src/console.mjs'

it('closes console delivery and drop accounting at projection', () => {
  let log!: (value: string) => void
  const vm = { newFunction(_name: string, callback: typeof log) { log = callback; return { dispose() {} } },
    setProp() {}, getString(value: string) { return value } }
  const port = { postMessage: vi.fn() }
  const dropped = new BigInt64Array(new SharedArrayBuffer(16))
  let projecting = false
  installConsole(vm, port, { limit: 4, dropped, projecting: () => projecting })
  log('"a"')
  projecting = true
  log('"b"')
  log('"overflow"')
  expect(port.postMessage).toHaveBeenCalledTimes(1)
  expect([...dropped]).toEqual([0n, 0n])
})

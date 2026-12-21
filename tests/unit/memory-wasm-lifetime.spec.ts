import { execFileSync } from 'node:child_process'
import { expect, it } from 'vitest'

it('releases memory and compaction WASM handles when finalizers are unavailable', () => {
  const script = `
    import assert from 'node:assert/strict'
    import { readFileSync } from 'node:fs'
    import { resolve } from 'node:path'
    import { pathToFileURL } from 'node:url'
    globalThis.FinalizationRegistry = undefined
    const stage = resolve(process.env.CARGO_TARGET_DIR ?? 'target', 'sdk-wasm')
    const wasm = await import(pathToFileURL(resolve(stage, 'sdk.js')))
    wasm.initSync({ module: readFileSync(resolve(stage, 'sdk_bg.wasm')) })
    const { installRustRuntime } = await import('./packages/core/src/internal/rust-runtime/index.ts')
    const live = new Set()
    const track = constructor => {
      const free = constructor.prototype.free
      constructor.prototype.free = function () {
        assert.equal(live.delete(this), true)
        return Reflect.apply(free, this, [])
      }
      return new Proxy(constructor, { construct(target, args) {
        const value = Reflect.construct(target, args)
        live.add(value)
        return value
      } })
    }
    installRustRuntime('wasm', { ...wasm, MemoryCapacity: track(wasm.MemoryCapacity),
      CompactionState: track(wasm.CompactionState) }, false)
    const { AgentMemory } = await import('./packages/core/src/agent/memory/memory.ts')
    const { createCompactionState } = await import('./packages/core/src/agent/memory/compaction-state.ts')
    const memory = new AgentMemory([], { maxItems: 2 })
    const first = memory.remember({ kind: 'fact', content: 'one' })
    memory.remember({ id: 'memory-8', kind: 'fact', content: 'eight' })
    assert.throws(() => memory.remember({ kind: 'fact', content: 'extra' }), RangeError)
    assert.equal(memory.forget(first.id), true)
    assert.equal(memory.remember({ kind: 'fact', content: 'nine' }).id, 'memory-9')
    assert.deepEqual(AgentMemory.fromSnapshot(memory.snapshot()).items(), memory.items())
    const state = createCompactionState()
    state.resetOverflowTurn(3)
    state.completeOverflow()
    assert.equal(state.isOverflowTurn(3), true)
    assert.equal(state.allowOverflow(1), false)
    state.setPressureBackoff(1)
    assert.equal(state.consumePressureCooldown(), true)
    assert.equal(state.consumePressureCooldown(), false)
    assert.equal(live.size, 0)
  `
  expect(() => execFileSync(process.execPath, ['--experimental-transform-types', '--no-warnings', '--input-type=module', '--eval', script], {
    cwd: new URL('../../', import.meta.url),
  })).not.toThrow()
})

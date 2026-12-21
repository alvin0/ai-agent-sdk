import { requireRustRuntime } from '../../packages/core/src/internal/rust-runtime/index.ts'
import { expect, it, vi } from 'vitest'
import { ToolRegistry } from '../../packages/core/src/agent/tool/registry.ts'
import { defineTool, type ToolDefinition } from '../../packages/core/src/agent/tool/definition.ts'

type Definition = ToolDefinition<never>
const key = Symbol.for('@alvin0/ai-agent-sdk/register-tool-batch')
type Bulk = { [key](definitions: readonly Definition[]): { snapshot: readonly Definition[], dispose(): void } }
function definition(name: string): Definition {
  return { name, description: 'test tool', parameters: {}, execute() {} }
}

it('publishes ordered registrations in one batch and keeps snapshots independent of disposal', () => {
  const registry = new ToolRegistry() as ToolRegistry & Bulk
  const base = definition('base')
  registry.register(base)
  const entries = Array.from({ length: 160 }, (_, i) => definition('t' + i))
  const runtime = requireRustRuntime() as unknown as { toolRegistryBatch(input: string): string }
  const admission = vi.spyOn(runtime, 'toolRegistryBatch')
  const installed = (() => {
    try {
      const result = registry[key](entries)
      expect(admission).toHaveBeenCalledTimes(1)
      return result
    } finally {
      admission.mockRestore()
    }
  })()
  expect(installed.snapshot).toEqual([base, ...entries])
  expect(installed.snapshot[160]).toBe(entries[159])
  expect(registry.names()).toEqual(installed.snapshot.map(tool => tool.name))
  installed.dispose()
  const later = definition('t0')
  registry.register(later)
  installed.dispose()
  expect(registry.get('t0')).toBe(later)
  expect(installed.snapshot).toHaveLength(161)
  expect(registry[key]([]).snapshot).toEqual([base, later])
})

it('rejects duplicates and bad fields atomically with the same errors as registration', () => {
  const registry = new ToolRegistry() as ToolRegistry & Bulk
  registry.register(definition('base'))
  for (const last of [definition('base'), definition('first'), definition(''),
    { ...definition('x'), description: '' }, { ...definition('x'), timeoutMs: NaN }]) {
    const batch = [definition('first'), last]
    const legacy = new ToolRegistry()
    legacy.register(definition('base'))
    const attempt = (action: () => unknown) => {
      try { action() } catch (error) {
        if (error instanceof Error && 'code' in error) return [error.code, error.message]
        throw error
      }
      throw new Error('Expected registration to fail')
    }
    expect(attempt(() => registry[key](batch))).toEqual(attempt(() => legacy.registerAll(batch)))
    expect(registry.names()).toEqual(['base'])
  }
})

it('installs an immutable Rust capture without re-reading its schema and retains duplicate validation', () => {
  const registry = new ToolRegistry()
  const tool = defineTool({ name: 'one', description: 'one', parameters: {}, execute() {} })
  const runtime = requireRustRuntime() as unknown as { agentJsBridge(...args: unknown[]): unknown }
  const bridge = vi.spyOn(runtime, 'agentJsBridge')
  try {
    const release = registry.register(tool)
    expect(bridge).not.toHaveBeenCalled()
    expect(registry.get('one')).toBe(tool)
    expect(() => registry.register(tool)).toThrow(/already registered/)
    expect(bridge).toHaveBeenCalledTimes(1)
    release()
    const replacement = defineTool({ ...tool })
    registry.register(replacement)
    release()
    expect(registry.get('one')).toBe(replacement)
  } finally {
    bridge.mockRestore()
  }
})

it('preserves exact UTF-16 tool names and rejects duplicates atomically', () => {
  const registry = new ToolRegistry() as ToolRegistry & Bulk
  const names = ['a\ud800', 'a\udc00', 'a\ufffd', 'a\ue000\ue001', 'a\\ud800', 'a🧪']
  const installed = registry[key](names.map(definition))
  expect(installed.snapshot.map(tool => tool.name)).toStrictEqual(names)
  for (const name of names) {
    expect(() => registry[key]([definition('other'), definition(name)])).toThrow(`a tool named "${name}" is already registered`)
    expect(registry.names()).toEqual(names)
  }
  installed.dispose()
  expect(() => registry[key]([definition(names[0]!), definition(names[0]!)])).toThrow(/already registered/)
  expect(registry.names()).toEqual([])
})

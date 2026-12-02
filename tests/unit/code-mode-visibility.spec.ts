import { expect, it, vi } from 'vitest'
import { ToolRegistry } from '../../packages/core/src/agent/tool/registry.ts'
import { modelToolCatalog } from '../../packages/core/src/agent/tool/program-exposure.ts'

it('enumerates a snapshot without resolving grants for each schema', () => {
  const registry = new ToolRegistry()
  for (let i = 0; i < 513; i++) registry.register({ name: 't' + i, description: 'Test',
    parameters: { type: 'object' }, execute: () => true })
  const grants = Array.from({ length: 16 }, (_, i) => ({ tool: 'p' + i, allow: ['t' + i],
    maxCalls: 1, exposure: 'code-only' as const }))
  const get = vi.spyOn(registry, 'get')
  const visible = modelToolCatalog(registry, grants)!
  for (let i = 0; i < 100; i++) expect(visible.schemas()).toHaveLength(497)
  expect(get.mock.calls.length).toBeLessThanOrEqual(grants.length)
})

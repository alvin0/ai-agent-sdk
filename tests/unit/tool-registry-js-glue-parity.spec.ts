import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { AgentSdkError } from '../../packages/core/src/errors/agent-sdk-error.ts'
import { ToolRegistry } from '../../packages/core/src/agent/tool/registry.ts'
import type { ToolDefinition } from '../../packages/core/src/agent/tool/definition.ts'

const fixture = new URL('../fixtures/parity/tool/registry-glue.json', import.meta.url)
const tool = (name: string): ToolDefinition<never> => ({
  name, description: 'Inspect ' + name, parameters: { type: 'object' }, execute() {},
  isConcurrencySafe() { return this.name === name },
})

it('replays registry rollback, live views, and schema isolation', () => {
  const registry = new ToolRegistry()
  const first = tool('first')
  const dispose = registry.register(first)
  const allow = registry.view({ allow: ['first'] })
  const deny = registry.view({ deny: ['first'] })
  const failures: { message: string; code: string }[] = []
  const capture = (operation: () => unknown) => {
    try { operation() } catch (error) {
      if (!(error instanceof AgentSdkError)) throw error
      failures.push({ message: error.message, code: error.code })
    }
  }
  capture(() => registry.registerAll([tool('transient'), tool('first')]))
  const afterRollback = registry.names()
  capture(() => registry.view({ deny: ['unknown'] }))
  capture(() => registry.register({ ...tool('invalid'), timeoutMs: -1 }))
  registry.register(tool('second'))
  const schema = deny.schemas()[0]!
  const mode = registry.executionMode('first', {})
  dispose()
  registry.register(tool('first'))
  dispose()
  const actual = { afterRollback, failures, allow: allow.names(), deny: deny.names(), schema, mode,
    frozenParameters: Object.isFrozen(schema.parameters), registrationOrder: registry.names() }
  expect(actual).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

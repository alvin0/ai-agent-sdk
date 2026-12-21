import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { AgentSdkError } from '../../packages/core/src/errors/agent-sdk-error.ts'
import { captureToolDefinitions } from '../../packages/core/src/agent/tool/capture.ts'
import { defineTool, executionModeOf, renderJsonValue, type ToolDefinition } from '../../packages/core/src/agent/tool/definition.ts'
import type { JsonValue } from '../../packages/core/src/primitives/json.ts'

const fixture = new URL('../fixtures/parity/tool/definition-glue.json', import.meta.url)

it('replays captured tool definitions, receiver order, validation, and rendering', () => {
  const order: string[] = []
  const parameters = { type: 'object' }
  const source = {
    name: 'inspect', description: 'Inspect something.', parameters, timeoutMs: 3_000_000_000,
    budgetExempt: true as const, experimentalOutputSchema: { type: 'number' },
    get execute() {
      order.push('capture:execute')
      return function (this: ToolDefinition, value: unknown) {
        order.push('execute:' + (this === source))
        return value as JsonValue
      }
    },
    parse(value: unknown) {
      order.push('parse:' + (this === source))
      return value
    },
    isConcurrencySafe() {
      order.push('classify:' + (this === source))
      return true
    },
  }
  const [captured] = captureToolDefinitions([source])
  parameters.type = 'array'
  const argument = captured!.parse!(7)
  const result = captured!.execute(argument, {} as never)
  const mode = executionModeOf(captured, argument)
  const cause = Object.freeze({ reason: 'descriptor failure' })
  const definitions = [
    { ...source, name: ' spaced ' },
    { ...source, timeoutMs: 0 },
    { ...source, maxOutputTokens: 1.5 },
    new Proxy(source, { getOwnPropertyDescriptor() { throw cause } }),
  ]
  const invalid = definitions.map(definition => {
    try {
      defineTool(definition)
      throw new Error('invalid definition accepted')
    } catch (error) {
      if (!(error instanceof AgentSdkError)) throw error
      return { message: error.message, code: error.code, originalCause: error.cause === cause }
    }
  })
  const rendered = [undefined, '', 'literal', { a: 1 }].map(value => renderJsonValue(value))
  const actual = {
    order, result, mode, invalid, rendered, keys: Object.keys(captured!),
    parameters: captured!.parameters, outputSchema: captured!.experimentalOutputSchema,
    timeout: captured!.timeoutMs,
    frozen: [captured, captured!.parameters, captured!.experimentalOutputSchema].every(Object.isFrozen),
  }
  expect(actual).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

it('preserves live render values and synchronous descriptor exceptions', () => {
  const value = '\ud800'
  expect(renderJsonValue(value)).toEqual([{ type: 'text', text: value }])
  const cause = Object.freeze({ kind: 'formatter failure' })
  const thrown = () => {
    try { renderJsonValue({ toJSON() { throw cause } } as unknown as JsonValue) }
    catch (error) { return error }
    return undefined
  }
  expect(thrown()).toBe(cause)
  expect(renderJsonValue({ toJSON() {} } as unknown as JsonValue)).toStrictEqual([{ type: 'text', text: undefined }])
})

import { describe, expect, it, vi } from 'vitest'
import { captureInvocationOptions, captureRuntimeSessionOptions } from '../../../packages/core/src/composition/agent/options.ts'
import recording from '../../fixtures/parity/composition/agent-option-capture.json'

describe('recorded agent option capture', () => {
  it.each(recording.structured)('captures structured output for $scenario', row => {
    const readAccessor = vi.fn(() => row.jsonSchema)
    const schema = {
      jsonSchema: row.jsonSchema,
      label: 'bound',
      parse(value: unknown) { return { label: this.label, value } },
    }
    if (row.scenario === 'invalid-parser') Object.defineProperty(schema, 'parse', { value: 0 })
    if (row.scenario === 'schema-accessor') Object.defineProperty(schema, 'jsonSchema', { get: readAccessor })
    const run = () => captureInvocationOptions({ structuredOutput: { name: 'answer_schema', schema } })
    if (row.outcome.error) {
      expect(run).toThrow(expect.objectContaining(row.outcome.error))
    } else {
      const result = run().structuredOutput!
      expect({
        name: result.name,
        schema: result.schema.jsonSchema,
        parsed: result.schema.parse('sample'),
        frozen: Object.isFrozen(result) && Object.isFrozen(result.schema),
      }).toEqual(row.outcome)
    }
    expect(readAccessor).toHaveBeenCalledTimes(row.trace.length)
  })

  it('captures empty session options', () => {
    const result = captureRuntimeSessionOptions({})
    expect({ result, frozen: Object.isFrozen(result) }).toEqual(recording.session)
  })
})

import { expect, it } from 'vitest'
import { ModelAdapter } from '@alvin0/ai-agent-sdk-core'
import type { StreamChunk } from '@alvin0/ai-agent-sdk-core/provider'
import { booleanQuestion, llmDecisionAdapter } from '@alvin0/ai-agent-sdk-decision-adapter'

it('closes the decision stream at an invalid chunk without reading ahead', async () => {
  const trace: string[] = []
  class InvalidStream extends ModelAdapter {
    override async *stream(): AsyncIterable<StreamChunk> {
      try {
        trace.push('first')
        yield { type: 'block-start', index: 0, blockType: 'image' }
        trace.push('second')
        throw new Error('unexpected read')
      } finally {
        trace.push('closed')
      }
    }
  }
  const adapter = llmDecisionAdapter({ adapter: new InvalidStream() })
  await expect(adapter.evaluate({
    provider: 'fixture', model: 'fixture', state: 'sample', questions: { q: booleanQuestion('Proceed?') },
  })).rejects.toMatchObject({ code: 'MALFORMED_RESPONSE' })
  expect(trace).toEqual(['first', 'closed'])
})

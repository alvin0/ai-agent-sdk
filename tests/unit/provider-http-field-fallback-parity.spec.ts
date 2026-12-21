import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { ModelAdapter, type GenerateOptions, type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { FieldFallbackAdapter } from '@alvin0/ai-agent-sdk-provider-http'

const fixture = new URL('../fixtures/parity/provider-http/field-fallback.json', import.meta.url)

it('replays field rejection, lazy dispatch, and early iterator close', async () => {
  const trace: string[] = []
  const failure = new Error('optional field rejected')
  class Primary extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      trace.push('primary')
      throw failure
    }
  }
  class Fallback extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      trace.push('fallback')
      try {
        yield { type: 'text-delta', delta: 'offline' } as unknown as StreamChunk
      } finally {
        trace.push('closed')
      }
    }
  }
  const adapter = new FieldFallbackAdapter(new Primary(), new Fallback(), {
    isFieldRejection(error) {
      trace.push(error === failure ? 'original-failure' : 'wrapped-failure')
      return error === failure
    },
  })
  const options = {} as GenerateOptions
  const first = adapter.stream(options)[Symbol.asyncIterator]()
  trace.push('opened')
  const firstValue = await first.next()
  await first.return?.()
  const second = adapter.stream(options)[Symbol.asyncIterator]()
  const secondValue = await second.next()
  await second.return?.()
  const data = { trace, firstValue, secondValue }
  expect(data).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

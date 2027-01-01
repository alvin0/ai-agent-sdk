import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { ModelAdapter, type GenerateOptions, type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { FieldFallbackAdapter } from '@alvin0/ai-agent-sdk-provider-http'

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(directory, 'field_fallback.json')

async function exercise(recognize: boolean) {
  const trace: string[] = []
  const failure = new Error('optional field rejected')
  class Primary extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      trace.push('primary')
      yield { type: 'text-delta', index: 0, text: 'started' }
      throw failure
    }
  }
  class Backup extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      trace.push('backup')
      try {
        yield { type: 'text-delta', index: 0, text: 'retry' }
      } finally {
        trace.push('closed')
      }
    }
  }
  const model = new FieldFallbackAdapter(new Primary(), new Backup(), {
    isFieldRejection(error) {
      expect(error).toBe(failure)
      trace.push('check')
      return recognize
    },
  })
  const request = { provider: 'fixture', model: 'gpt-6-luna', messages: [] } as GenerateOptions
  const open = () => model.stream(request)[Symbol.asyncIterator]()
  const lazy = open()
  const first = open()
  const second = open()
  trace.push('opened')
  for (const stream of [first, second, first, second, lazy]) {
    try {
      const result = await stream.next()
      if (result.done || result.value.type !== 'text-delta') throw new Error('expected text')
      trace.push(result.value.text)
    } catch (error) {
      expect(error).toBe(failure)
      trace.push('error')
    }
  }
  for (const stream of [first, second, lazy]) await stream.return?.()
  return trace
}

it('retries concurrent rejections, rechecks on first read and closes the selected stream', async () => {
  const report = { allowed: await exercise(true), refused: await exercise(false) }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { parseSse } from '@alvin0/ai-agent-sdk-provider-http'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'sse_reader.json')

async function read(chunks: number[][], stop: boolean) {
  const trace: unknown[] = []
  const stream = new ReadableStream<Uint8Array>({
    pull(controller) {
      trace.push('pull')
      const bytes = chunks.shift()
      if (bytes) controller.enqueue(new Uint8Array(bytes))
      else controller.close()
    },
    cancel() { trace.push('cancel') },
  }, { highWaterMark: 0 })
  for await (const event of parseSse(stream, () => trace.push('activity'))) {
    trace.push({ event: event.event ?? null, data: event.data })
    if (stop) break
  }
  return trace
}

const bytes = (s: string) => [...new TextEncoder().encode(s)]
const frame = bytes('\uFEFFevent: delta\r\ndata: a 🦋\r\ndata: b\r\n\r\n')
const batch = bytes(Array.from({ length: 271 }, (_, i) => 'data: ' + i + '\n\n').join('') + ': ping\n\n')
const cases = [
  [batch, bytes('data: last\n\n')],
  [[], bytes(': beat\n\n: two\nevent: name\rdata:\r\rdata: incomplete')],
  [[...bytes('data: '), 240, 159], [65, 128, 10, 10]],
  [bytes('data: first\n\ndata: second\n\n'), bytes('data: third\n\n')],
  ...frame.slice(1).map((_, i) => [frame.slice(0, i + 1), frame.slice(i + 1)]),
]

it('replays every byte split, comments, EOF, demand, malformed UTF-8 and early cancellation', async () => {
  const rows = []
  for (const [i, chunks] of cases.entries()) {
    const stop = i === 3
    rows.push({ chunks, stop, trace: await read([...chunks], stop) })
  }
  expect(rows).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

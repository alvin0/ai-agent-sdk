import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { callA2A } from '../../packages/a2a/src/internal/rust-runtime/index.ts'
import { RustJsonRpcFactory } from '../../packages/a2a/src/client/rpc-transport.ts'
import { callCodeMode, runCodeMode } from '../../packages/code-mode/src/runtime.ts'
import type { AgentCard, SendMessageRequest } from '@a2a-js/sdk'

interface Record {
  op: string
  args: unknown[]
  expected: unknown
}

function fixture(path: string): unknown {
  return JSON.parse(readFileSync(new URL('../fixtures/parity/' + path, import.meta.url), 'utf8')) as unknown
}

for (const [area, call] of [['a2a', callA2A], ['code-mode', callCodeMode]] as const) {
  describe(area + ' TypeScript parity', () => {
    const records = fixture(area + '/portable.json') as Record[]
    for (const [i, { op, args, expected }] of records.entries()) {
      it(`${op} (${i + 1})`, () => expect(call(op, ...args)).toEqual(expected))
    }
  })
}

describe('Code Mode source encoding parity', () => {
  const records = fixture('code-mode/source-utf16.json') as (Omit<Record, 'args'> & { args: string })[]
  for (const [i, { op, args, expected }] of records.entries()) {
    it(`${op} (${i + 1})`, () => expect(callCodeMode(op, ...JSON.parse(args) as unknown[])).toEqual(expected))
  }
})

it('preserves JavaScript UTF-16 code units across the Code Mode callback', async () => {
  const { args, expected } = fixture('code-mode/output-utf16.json') as { args: string; expected: string }
  const [run, limits, toolsUsed] = JSON.parse(args) as unknown[]
  const result = await runCodeMode(limits, async () => ({ run, toolsUsed }))
  expect(result).toEqual(JSON.parse(expected))
  expect(callCodeMode('output', run, limits, toolsUsed)).toEqual(result)
})

interface RpcRecord {
  stream: boolean
  request: unknown
  input: SendMessageRequest
  wire: string
  expected: unknown
}

describe('A2A JSON-RPC transport parity', () => {
  const records = [
    ...fixture('a2a/rpc.json') as RpcRecord[],
    ...fixture('a2a/rpc-decimal-id.json') as RpcRecord[],
  ]
  for (const [i, record] of records.entries()) {
    it(`handles ${record.stream ? 'streaming' : 'unary'} responses (${i + 1})`, async () => {
      const factory = new RustJsonRpcFactory(async (url, options) => {
        expect(url).toBe('https://example.org/')
        expect(JSON.parse(String(options?.body))).toEqual(record.request)
        return new Response(record.wire, { headers: {
          'content-type': record.stream ? 'text/event-stream' : 'application/json',
        } })
      }, false)
      const transport = await factory.create('https://example.org/', { supportedInterfaces: [] } as unknown as AgentCard)
      const result = record.stream
        ? await collect(transport.sendMessageStream(record.input))
        : await transport.sendMessage(record.input)
      expect(JSON.parse(JSON.stringify(result))).toEqual(record.expected)
    })
  }
})

async function collect<T>(stream: AsyncIterable<T>): Promise<T[]> {
  const values: T[] = []
  for await (const value of stream) values.push(value)
  return values
}

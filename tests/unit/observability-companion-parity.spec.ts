import { ModelAdapter } from '@alvin0/ai-agent-sdk-core'
import type { ObservationBatch } from '@alvin0/ai-agent-sdk-core/observability'
import { FetchObservationExporter } from '@alvin0/ai-agent-sdk-observability-fetch'
import { describe, expect, it } from 'vitest'
import observations from '../fixtures/parity/observability-companions/policy.json'
import journal from '../fixtures/parity/observability-companions/journal.json'
import browser from '../fixtures/parity/observability-companions/browser-batch.json'
import frames from '../fixtures/parity/observability-companions/frames.json'
import fetchFixture from '../fixtures/parity/observability-companions/fetch.json'
import reports from '../fixtures/parity/testkit/report.json'
import scripts from '../fixtures/parity/testkit/scripts.json'
import assertions from '../fixtures/parity/testkit/assertions.json'

const batch: ObservationBatch = { ...fetchFixture.batch, schemaVersion: 1 }
const key = Symbol.for('@alvin0/ai-agent-sdk/observation-companions')
const adapter = ModelAdapter as unknown as Record<symbol, {
  policy(operation: string, input: unknown, effect: (kind: string, payload: unknown) => unknown): unknown
}>
const cases = [...observations, ...journal, ...browser, ...frames, ...reports, ...assertions, ...scripts]
type Row = typeof cases[number]

function effect(row: Row, kind: string, payload: unknown): unknown {
  if (kind === 'clock') return 42_890
  if (kind === 'url') {
    const url = new URL(payload as string)
    return { hostname: url.hostname, scheme: url.protocol.slice(0, -1),
      ...(url.port ? { port: Number(url.port) } : {}) }
  }
  if (kind === 'isoDate') {
    return typeof payload === 'string' && Number.isFinite(Date.parse(payload)) && new Date(payload).toISOString() === payload
  }
  if (kind === 'render' && typeof row.input === 'object' && row.input !== null && 'event' in row.input) {
    const data = (row.input.event as { data: Record<string, unknown> }).data
    const { key, last } = payload as { key: string; last: boolean }
    const value = data[key]
    return value === undefined || (value === null && !last) ? null
      : { value: typeof value === 'string' ? value : JSON.stringify(value) }
  }
  throw new Error(`Unexpected parity effect ${kind}`)
}

describe('TypeScript recordings for observation companions and testkit', () => {
  it.each(cases)('replays $operation', row => {
    const actual = adapter[key]!.policy(row.operation, row.input, (kind, payload) => effect(row, kind, payload))
    expect(actual).toEqual(row.expected)
  })

  it('replays the fetch retry and acknowledgment', async () => {
    const delays: number[] = []
    let count = 0
    const exporter = new FetchObservationExporter({
      endpoint: 'https://example.org/events',
      random: () => 0.5,
      delay: async milliseconds => { delays.push(milliseconds) },
      now: () => 0,
      fetch: async (_url, init) => {
        expect(init?.body).toBe(JSON.stringify(batch))
        count++
        if (count === 1) return new Response(null, { status: 429, headers: { 'retry-after': '0.025' } })
        if (count === 2) return new Response(null, { status: 503 })
        return Response.json({ acceptedBatchId: batch.batchId })
      },
    })
    const ack = await exporter.export(batch, new AbortController().signal)
    expect({ delays, count, ack }).toEqual({ delays: fetchFixture.delays, count: fetchFixture.count, ack: fetchFixture.ack })
  })

  it('preserves the value thrown from synchronous and asynchronous host callbacks', async () => {
    const thrown = { sentinel: true }
    let failure: unknown
    try { adapter[key]!.policy('storage.effect', 'parity', () => { throw thrown }) }
    catch (error) { failure = error }
    expect(failure).toBe(thrown)

    const exporter = new FetchObservationExporter({
      endpoint: 'https://example.org/events',
      delay: async () => { throw thrown },
      fetch: async () => new Response(null, { status: 503 }),
    })
    await expect(exporter.export(batch, new AbortController().signal)).rejects.toBe(thrown)
  })
})

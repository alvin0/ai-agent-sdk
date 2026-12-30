import { readFileSync } from 'node:fs'
import { appendFile, mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { fetchObservationExporter } from '@alvin0/ai-agent-sdk-observability-fetch'
import { jsonlObservationExporter, recoverRuntimeObservationJournal } from '@alvin0/ai-agent-sdk-observability-node'
import type { ObservationEvent, RunTerminalRecord } from '@alvin0/ai-agent-sdk-core'

const file = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(file, 'observation_sinks.json')
const signal = new AbortController().signal
const at = '2026-12-04T03:00:00.000Z'
const resource = { sdkName: 'ai-agent-sdk', sdkVersion: 'test', runtime: 'node' } as const
const traceId = '1123456789abcdef0123456789abcdef' as ObservationEvent['correlation']['traceId']
const runId = 'fixture-run'
const event: ObservationEvent = {
  schemaVersion: 1, eventId: '0123456789abcdef0123456789abcdef', sequence: 1,
  name: 'sdk.model.call', phase: 'point', priority: 'normal', monotonicMs: 0, occurredAt: at,
  correlation: { traceId, spanId: '0123456789abcdef' as ObservationEvent['correlation']['spanId'],
     parentSpanId: null, runId },
  resource, data: { text: 'héllo 🐱' },
}
const none = { total: 0, success: 0, error: 0, aborted: 0, rejected: 0, unknown: 0 }
const coverage = { logicalCalls: 0, attempts: 0, complete: 0, partial: 0, estimated: 0, missing: 0,
  notApplicable: 0, possiblyBilledAttemptsWithoutUsage: 0 }
const terminal: RunTerminalRecord = {
  kind: 'run-terminal-record', runId, traceId, startedAt: at, endedAt: at, durationMs: 0,
  status: 'success', usage: { reported: {}, coverage, authoritative: false }, modelCalls: [], toolSourceSnapshots: [],
  operationCounts: {
    turn: none, 'model-call': none, 'provider-attempt': none, tool: none, compaction: none, hook: none,
    'user-input': none, skill: none, memory: none, credential: none, integration: none,
  }, errors: [],
}
const batch = { id: 'recorded-delivery', resource, events: [event], runRecords: [terminal] }

async function remote() {
  const calls: unknown[] = []
  const exporter = fetchObservationExporter({
    id: 'fixture', endpoint: 'https://telemetry.example.test/v1/runtime',
    headers: { 'x-purpose': 'tests' },
    async fetch(input, init) {
      const request = new Request(input, init)
      calls.push({ url: request.url, method: request.method, headers: Object.fromEntries(request.headers.entries()),
        body: await request.text() })
      return new Response(null, { status: 204 })
    },
  })
  const ack = await exporter.export(batch, signal)
  return { calls, ack }
}

async function journal(rootDir: string) {
  const exporter = jsonlObservationExporter({ rootDir, mode: 'audit' })
  await exporter.ready?.(signal)
  const ack = await exporter.export(batch, signal)
  const replay = await exporter.export(batch, signal)
  let failure
  try {
    await exporter.export({ ...batch, events: [{ ...event, data: { text: 'changed' } }] }, signal)
  } catch (e) {
    failure = (e as Error).message
  }
  await exporter.shutdown?.(signal)
  const initial = await recoverRuntimeObservationJournal(rootDir)
  const record = initial.records.at(-1)
  if (!record) throw new Error('missing journal record')
  await appendFile(join(rootDir, 'runtime-delivery', record.segment), '{"torn":')
  const recovered = await recoverRuntimeObservationJournal(rootDir)
  return { ack, replay, failure, initial: initial.records.map(item => item.item),
    items: recovered.records.map(item => item.item), truncated: recovered.truncatedSegments.length,
    quarantined: recovered.quarantinedSegments.length }
}

it('compares journal deduplication, repair and remote delivery including terminal records', async () => {
  const root = await mkdtemp(join(tmpdir(), 'fixture-delivery-'))
  try {
    const report = { batch, journal: await journal(root), remote: await remote() }
    expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
  } finally {
    await rm(root, { recursive: true, force: true })
  }
})

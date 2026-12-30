import { expect, it } from 'vitest'
import { createAgentRuntime, defineObservationExporter, type DiagnosticSnapshot } from '@alvin0/ai-agent-sdk-core'
import { openAiPlugin } from '@alvin0/ai-agent-sdk-provider-openai'
import { frames, text } from './upgrade-stream-pipeline-fixture'

const names = [
  'agent.run', 'skill.operation', 'skill.operation', 'memory.operation', 'memory.operation', 'agent.turn',
  'hook.call', 'memory.operation', 'memory.operation', 'hook.call', 'model.call', 'credential.operation',
  'credential.operation', 'provider.attempt', 'provider.attempt', 'model.call', 'agent.turn', 'agent.run',
]
const starts = new Set([1, 2, 4, 6, 7, 8, 11, 12, 14])
const expected = [
  ...[1, 2, 3, 4].map(sequence => [sequence, 'sdk.log', 'point']),
  ...names.map((name, index) => [index + 1, 'sdk.' + name, starts.has(index + 1) ? 'start' : 'end']),
]

function check(snapshot: DiagnosticSnapshot, limit: number, count: number, accepted: number) {
  expect(snapshot.events.map(event => [event.sequence, event.name, event.phase]))
    .toEqual(expected.slice(0, count).slice(-limit))
  expect(snapshot.retainedEvents).toBe(Math.min(count, limit))
  expect(snapshot.evictedEvents).toBe(Math.max(count - limit, 0))
  expect(snapshot.observationHealth.accepted).toBe(accepted)
}

function registration(sent: unknown[]) {
  const exporter = defineObservationExporter({
    id: 'test-sink',
    supportedBoundaries: ['none'],
    export: async batch => {
      sent.push(...batch.events.map(event => [event.sequence, event.name, event.phase]))
      return {
        batchId: batch.id,
        acceptedEventIds: batch.events.map(event => event.eventId),
        acceptedRunIds: batch.runRecords.map(record => record.runId),
      }
    },
  })
  return { exporter, ownership: 'borrowed', requirement: 'best-effort', boundary: 'none' } as const
}

it.each([[40, false], [3, false], [40, true], [3, true]] as const)(
  'preserves HTTP diagnostics before and after settlement with limit %i and exporter %s',
  async (limit, installed) => {
    const sent: unknown[] = []
    let during!: DiagnosticSnapshot
    const fetch = async (): Promise<Response> => {
      during = runtime.diagnostics()
      return new Response(frames('responses').join(''), { headers: { 'content-type': 'text/event-stream' } })
    }
    const runtime = await createAgentRuntime({
      providers: [openAiPlugin({ apiKey: 'fixture', fetch })],
      diagnosticMaxEvents: limit,
      ...(installed ? { observability: { exporters: [registration(sent)] } } : {}),
    })
    const model = { provider: 'openai', id: 'gpt-6-luna' }
    const session = runtime.agent({ id: 'http', model, instructions: 'Read.' }).createSession({})
    try {
      const pending = session.run('hi')
      const initial = runtime.diagnostics()
      expect((await pending).text).toBe(text)
      check(initial, limit, 5, 5)
      check(during, limit, 18, 18)
      check(runtime.diagnostics(), limit, 22, 23)
    } finally {
      await session.close()
      await runtime.close()
    }
    expect(sent).toEqual(installed ? expected : [])
  },
)

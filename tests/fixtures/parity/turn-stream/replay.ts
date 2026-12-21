import { History, runTurn } from '../../../../packages/core/src/agent-public.ts'
import {
  createTextMessage, ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk,
} from '../../../../packages/core/src/index.ts'

const answer: StreamChunk[] = [
  { type: 'text-delta', index: 0, text: 'hello' },
  { type: 'block-end', index: 0, block: { type: 'text', text: 'hello' } },
  { type: 'finish', reason: { kind: 'stop' } },
]

export const scenarios = [
  { name: 'complete', chunks: answer },
  { name: 'event limit', chunks: answer, maxModelStreamEvents: 1 },
  { name: 'byte limit', chunks: answer, maxModelResponseBytes: 64 },
  { name: 'request limit', chunks: answer, maxModelRequestBytes: 1 },
  { name: 'idle timeout', chunks: [], block: true, modelIdleTimeoutMs: 10 },
  { name: 'total timeout', chunks: [], block: true, modelTimeoutMs: 10 },
] as const

export function replay(scenario: typeof scenarios[number]) {
  let release = () => {}
  const wait = new Promise<void>(resolve => { release = resolve })
  let opened = false
  let abortMessage: string | undefined
  let pulls = 0
  const events: unknown[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(['fixture'], new class extends ModelAdapter {
    override async *stream({ signal }: GenerateOptions): AsyncIterable<StreamChunk> {
      opened = true
      signal?.addEventListener('abort', () => {
        abortMessage = (signal.reason as Error).message
      }, { once: true })
      for (const chunk of scenario.chunks) {
        pulls++
        yield chunk
      }
      if ('block' in scenario) {
        pulls++
        await wait
      }
    }
  })
  const history = new History()
  history.append({ kind: 'user', message: createTextMessage('Say hello.') })
  async function run(tick: (ms: number) => Promise<void>) {
    const task = (async () => {
      for await (const event of runTurn({
        registry, history, config: { provider: 'fixture', model: 'gpt-6-luna' },
        ...('maxModelStreamEvents' in scenario ? { maxModelStreamEvents: scenario.maxModelStreamEvents } : {}),
        ...('maxModelResponseBytes' in scenario ? { maxModelResponseBytes: scenario.maxModelResponseBytes } : {}),
        ...('maxModelRequestBytes' in scenario ? { maxModelRequestBytes: scenario.maxModelRequestBytes } : {}),
        ...('modelIdleTimeoutMs' in scenario ? { modelIdleTimeoutMs: scenario.modelIdleTimeoutMs } : {}),
        ...('modelTimeoutMs' in scenario ? { modelTimeoutMs: scenario.modelTimeoutMs } : {}),
        teardownTimeoutMs: 10, bounds: { onExhausted: 'stop' },
      })) {
        if (event.type === 'text-delta') events.push({ type: event.type, text: event.text, phase: event.phase })
        if (event.type === 'turn-end') events.push({ type: event.type, reason: event.outcome.reason })
      }
    })()
    try {
      await tick(100)
      await task
      return { ...scenario, opened, pulls, ...(abortMessage === undefined ? {} : { abortMessage }), events }
    } finally {
      release()
    }
  }
  return run
}

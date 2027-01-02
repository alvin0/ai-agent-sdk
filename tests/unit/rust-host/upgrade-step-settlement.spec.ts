import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import {
  createUserMessage, defineAgent, ModelAdapter, ModelRegistry, type GenerateOptions,
} from '@alvin0/ai-agent-sdk-core'
import { History } from '@alvin0/ai-agent-sdk-core/agent'
import { answer, batch, fixture, rejected } from './upgrade-fixture'

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const file = join(directory, 'step_settlement.json')

function note(text: string, producer: string) {
  const message = createUserMessage({ source: { kind: 'app', producer }, content: [{ type: 'text', text }] })
  return { kind: 'user' as const, message }
}

async function warnings() {
  const history = new History()
  history.append(note('one', 'tool-loop-step-guard'))
  history.append(note('two', 'tool-loop-token-guard'))
  const seen: string[][] = []
  const Notification = [{
    handler(e: { notificationType: string, message: string }) {
      seen.push([e.notificationType, e.message])
      return { continue: false, stopReason: 'stop' }
    },
  }]
  const f = await fixture({ session: { history, lifecycleHooks: { Notification } }, replies: [answer()] })
  const error = await rejected(f.run())
  return [seen, error.code, error.message, f.model.requests.length]
}

async function ordered() {
  const history = new History()
  const hooks = { afterToolBatch() {
    f.session.inject('injected')
    history.append(note('appended', 'review'))
  } }
  const f = await fixture({ session: { history, hooks }, replies: [batch(), answer('result')] })
  const result = await f.run()
  const entries = f.session.snapshot().history.entries
  const saved = entries.flatMap(({ event }) => event.kind === 'user' ? event.message.content : [])
  const request = f.model.requests.at(-1)?.messages.flatMap(m => m.content)
  function texts(blocks: readonly {type: string, text?: string}[]) {
    return blocks.filter(block => block.type === 'text').map(block => block.text).slice(-2)
  }
  return { result: result.text, saved: texts(saved), request: texts(request ?? []) }
}

async function image(detail: string) {
  const calls: string[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(['p'], new class extends ModelAdapter {
    override async resolveModel(provider: string, id: string) {
      return { provider, id, name: id, inputModalities: ['text' as const, 'image' as const] }
    }
    override async *stream(input: GenerateOptions) {
      calls.push(input.model)
      yield* answer('ok')
    }
  }())
  const compaction = { auto: true, retainTokens: 10, maxInputTokens: 500, compactionRetries: 0,
    summarizationProvider: 'p', summarizationModel: 'summary' }
  const agent = defineAgent({ id: 'a', provider: 'p', model: 'gpt-6-luna', instructions: 'Test', compaction })
  const session = agent.createSession({ registry })
  try {
    session.inject('text '.repeat(800))
    const source = { kind: 'base64' as const, mediaType: 'image/png' as const, data: 'AAAA' }
    // Untyped JavaScript callers can supply an unrecognized detail.
    const content = [{ type: 'image' as const, detail: detail as 'low', source }]
    const result = await session.run(createUserMessage({ source: { kind: 'user' }, content }))
    return [calls, result.text]
  } finally {
    await session.close()
  }
}

it('settles warnings together and respects the boundary between a history append and inject', async () => {
  const rows = { warnings: await warnings(), ordered: await ordered(),
    bad: await image('bad'), low: await image('low') }
  expect(rows).toEqual(JSON.parse(readFileSync(file, 'utf8')))
})

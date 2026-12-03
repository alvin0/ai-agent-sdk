import { expect, it } from 'vitest'
import {
  createTextMessage, ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk,
} from '../../packages/core/src/index.ts'
import { defineAgent, type AgentSession } from '../../packages/core/src/agent/index.ts'
import { deferred } from '../../packages/core/src/agent/define/session/common.ts'

function fixture() {
  const requests: GenerateOptions[] = []
  class Adapter extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncIterable<StreamChunk> {
      requests.push(request)
      yield { type: 'block-end', index: 0, block: { type: 'text', text: 'done' } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(['fixture'], new Adapter())
  const agent = defineAgent({ id: 'prompt-test', provider: 'fixture', model: 'local',
    instructions: 'Follow the request.', compaction: false })
  return { registry, requests, agent }
}

it('pins the inspected objective when resuming an unanswered first prompt', async () => {
  const { registry, requests, agent } = fixture()
  const initial = agent.createSession({ registry })
  initial.inject('schedule Monday')
  const resumed = agent.resumeSession({ registry, snapshot: initial.snapshot(),
    lifecycleHooks: { UserPromptSubmit: [{ handler: () => ({ updatedPrompt: 'schedule Wednesday' }) }] },
  })
  await resumed.runPending()
  expect(resumed.memory.items()).toContainEqual(expect.objectContaining({
    id: 'original-objective', content: 'schedule Wednesday',
  }))
  expect(JSON.stringify(requests)).toContain('schedule Wednesday')
  expect(JSON.stringify(requests)).not.toContain('schedule Monday')
})

it('updates an objective saved by an older session across successive prompt replacements', async () => {
  const { registry, requests, agent } = fixture()
  const initial = agent.createSession({ registry })
  initial.inject('original version')
  const saved = agent.resumeSession({ registry, snapshot: initial.snapshot() })
  saved.history.append({ kind: 'user', message: createTextMessage('previous revision') },
    { op: 'replace', from: 1, to: 1 })
  const resumed = agent.resumeSession({ registry, snapshot: saved.snapshot(), lifecycleHooks: {
    UserPromptSubmit: [{ handler: () => ({ updatedPrompt: 'approved revision' }) }],
  } })
  await resumed.runPending()
  expect(resumed.memory.items()).toContainEqual(expect.objectContaining({ content: 'approved revision' }))
  const sent = JSON.stringify(requests)
  expect(sent).not.toContain('original version')
  expect(sent).not.toContain('previous revision')
})

it('preserves an explicit rollback of the original objective across repeated restores', async () => {
  const { registry, agent } = fixture()
  const initial = agent.createSession({ registry })
  initial.inject('Monday')
  const session = agent.resumeSession({ registry, snapshot: initial.snapshot(), lifecycleHooks: {
    UserPromptSubmit: [{ handler: () => ({ updatedPrompt: 'Wednesday' }) }],
  } })
  await session.runPending()
  session.memory.remember({ id: 'original-objective', kind: 'objective', content: 'Monday' })
  const first = agent.resumeSession({ registry, snapshot: structuredClone(session.snapshot()) })
  const second = agent.resumeSession({ registry, snapshot: structuredClone(first.snapshot()) })
  expect(second.memory.items()).toContainEqual(expect.objectContaining({ id: 'original-objective', content: 'Monday' }))
  expect(second.snapshot().memory.explicitOriginalObjective).toBe(true)
})

it('inspects steering that arrives while another pending prompt is being rewritten', async () => {
  const { registry, requests, agent } = fixture()
  const prompts: string[] = []
  let session: AgentSession
  session = agent.createSession({ registry, hooks: { beforeStep: () => {
    session.inject('first update')
    return { kind: 'proceed' }
  } }, lifecycleHooks: { UserPromptSubmit: [{ handler: async ({ prompt }) => {
    prompts.push(prompt)
    if (prompt === 'first update') {
      await Promise.resolve()
      session.inject('second update')
    }
    return { updatedPrompt: prompt.toUpperCase() }
  } }] } })
  await session.run('start')
  expect(prompts).toEqual(['start', 'first update', 'second update'])
  const sent = JSON.stringify(requests.map(request => request.messages))
  expect(sent).toContain('SECOND UPDATE')
  expect(sent).not.toContain('second update')
})

it('cancels late prompt admission before dispatching the request', async () => {
  const { registry, requests, agent } = fixture()
  const started = deferred<void>()
  const cancelled = deferred<void>()
  const controller = new AbortController()
  let session: AgentSession
  session = agent.createSession({ registry, hooks: { beforeStep: () => {
    session.inject('first update')
    return { kind: 'proceed' }
  } }, lifecycleHooks: { UserPromptSubmit: [{ handler: async ({ prompt, signal }) => {
    if (prompt === 'first update') session.inject('later update')
    if (prompt === 'later update') {
      signal.addEventListener('abort', () => cancelled.resolve(), { once: true })
      started.resolve()
      await cancelled.promise
    }
  } }] } })
  const running = session.run('start', { signal: controller.signal })
  await started.promise
  controller.abort()
  await expect(running).rejects.toThrow()
  await cancelled.promise
  expect(requests).toHaveLength(0)
})

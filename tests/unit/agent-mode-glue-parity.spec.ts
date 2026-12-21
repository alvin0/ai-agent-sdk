import { createTextMessage, ModelAdapter, ModelRegistry, type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { History, runAgent, UNCHANGED_ANSWER_MARKER } from '@alvin0/ai-agent-sdk-core/agent'
import { expect, it } from 'vitest'
import fixture from '../fixtures/parity/deep-mode/run-agent.json'
import hookFixture from '../fixtures/parity/deep-mode/end-hook.json'
import { History as SourceHistory } from '../../packages/core/src/agent/history/history.ts'
import { newDeepState } from '../../packages/core/src/agent/mode/mode-catalog.ts'
import { deepHooks } from '../../packages/core/src/agent/mode/run-agent-hooks.ts'
import type { TurnEndContext } from '../../packages/core/src/agent/loop/types.ts'

it('replays event delivery and completion for a split control marker', async () => {
  const registry = new ModelRegistry()
  const history = new History()
  history.append({ kind: 'user', message: createTextMessage('finish the task') })
  registry.registerAdapter(['fixture'], new class extends ModelAdapter {
    async * stream(): AsyncIterable<StreamChunk> {
      yield { type: 'text-delta', index: 0, text: UNCHANGED_ANSWER_MARKER.slice(0, 12) }
      yield { type: 'text-delta', index: 0, text: UNCHANGED_ANSWER_MARKER.slice(12) }
      yield { type: 'block-end', index: 0, block: { type: 'text', text: UNCHANGED_ANSWER_MARKER } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  })
  const events = []
  for await (const event of runAgent({ registry, history, maxTurns: 1, config: { provider: 'fixture', model: 'm' } })) {
    switch (event.type) {
      case 'agent-start': events.push({ type: event.type, mode: event.mode, maxTurns: event.maxTurns }); break
      case 'text-delta': case 'text-end': events.push({ type: event.type, text: event.text }); break
      case 'turn-end': events.push({ type: event.type, text: event.outcome.text }); break
      case 'agent-end': events.push({ type: event.type, text: event.outcome.text, completed: event.outcome.completed }); break
    }
  }
  expect(events).toEqual(fixture)
})

it('replays deep-mode draft retention and orphan-marker prompts', async () => {
  const history = new SourceHistory()
  const state = newDeepState()
  const hooks = deepHooks(undefined, history, state)
  const snapshots = []
  for (const [text, checked] of [['a draft', false], [UNCHANGED_ANSWER_MARKER, true], [UNCHANGED_ANSWER_MARKER, true]] as const) {
    if (checked) {
      state.draftAnswer = undefined
      state.markerReply = true
      state.completion = { summary: 'checked', evidence: [] }
    }
    await hooks.onTurnEnd!({ outcome: { text, reason: { kind: 'completed' } }, canContinue: true } as TurnEndContext)
    snapshots.push({ checked, text, draft: state.draftAnswer ?? null, attempts: state.unverifiedAnswers,
      nudged: state.orphanMarkerNudged, prompts: history.entries().length })
  }
  expect(snapshots).toEqual(hookFixture)
})

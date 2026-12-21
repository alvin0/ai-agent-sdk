import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { ModelAdapter } from '../../packages/core/src/contract/adapter.ts'
import { ModelError } from '../../packages/core/src/errors/model-error.ts'
import { createAssistantMessage, createTextMessage } from '../../packages/core/src/message/message.ts'
import {
  defaultOutputTokens, normalizeResolvedModelInfo, projectReplayForAdapter,
  resolveCallWithModelInfo, validateCatalogModels, validateModelCatalogSnapshot,
} from '../../packages/core/src/runtime/model-metadata.ts'

function capture(run: () => unknown, cause?: unknown) {
  try { return run() } catch (error) {
    if (!(error instanceof ModelError)) throw error
    return { name: error.name, code: error.code, message: error.message,
      ...(cause === undefined ? {} : { causeIdentity: error.cause === cause }) }
  }
}

function record() {
  const route = 'route'
  const base = { provider: route, id: 'model', name: 'Model' }
  const models = [base, { provider: route, id: '🛰', name: 'Sat' }]
  const snapshot = { provider: { id: route, name: 'Route' }, models, state: 'fresh', revision: 'r1',
    observedAt: '2026-01-01T00:00:00.000Z' } as const
  const catalog = validateModelCatalogSnapshot(route, snapshot, 2, 10_000)
  const cause = Object.freeze({ label: 'fixture getter failure' })
  const unserializable = Object.assign([...models], { toJSON() { throw cause } })
  const defaults = { contextWindow: 42, maxTokens: 40, inputModalities: ['text'] } as const
  const options = { defaults, maxBytes: 10_000 }
  const normalized = normalizeResolvedModelInfo(route, 'model', { ...base, maxOutputTokens: 30 }, options)
  const requested = { provider: route, model: 'model' }
  const info = { ...base, context: { contextWindow: 42, maxContextWindow: 64 }, defaultMaxTokens: 40,
    maxOutputTokens: 63 }
  class Adapter extends ModelAdapter { async *stream() {} }
  const adapter = new Adapter()
  const reply = createAssistantMessage({ content: [{ type: 'text', text: 'hi' }],
    source: { provider: route, model: 'model', replayState: { response: { id: 'r1' } } } })
  const history = { ...requested, messages: [createTextMessage('question'), reply] }
  const projected = projectReplayForAdapter(history, adapter, () => undefined)
  return {
    catalog: { value: catalog, frozen: Object.isFrozen(catalog) && Object.isFrozen(catalog.models),
      detached: catalog.models[0] !== base },
    duplicate: capture(() => validateCatalogModels(route, [base, base], 2, 10_000)),
    byteLimit: capture(() => validateCatalogModels(route, models, 2, 1)),
    serialization: capture(() => validateCatalogModels(route, unserializable, 2, 10_000), cause),
    normalized,
    invalidContext: capture(() => normalizeResolvedModelInfo(route, 'model',
      { ...base, context: { contextWindow: 42, maxContextWindow: 41 } }, options)),
    defaultCases: [[40, 30, 42], [40, 63, 40], [40, 63, null], [5, 5, 6]].map(([value, ceiling, context]) => ({
      value, ceiling, context,
      cap: defaultOutputTokens({ defaultMaxTokens: value!, maxOutputTokens: ceiling! }, {},
        context ?? undefined) ?? null,
    })),
    call: resolveCallWithModelInfo({ ...requested, contextWindow: 50, stop: ['end'] }, info),
    excessiveContext: capture(() => resolveCallWithModelInfo({ ...requested, contextWindow: 65 }, info)),
    closedContext: capture(() => resolveCallWithModelInfo({ ...requested, maxTokens: 42 }, info)),
    replay: { preserved: projectReplayForAdapter(history, adapter, () => adapter) === history,
      retainedUser: projected.messages[0] === history.messages[0], source: projected.messages[1]?.source },
  }
}

it('replays TypeScript model catalogs, limits, and replay projection', () => {
  const fixture = new URL('../fixtures/parity/runtime/model-metadata-js-glue.json', import.meta.url)
  expect(JSON.parse(JSON.stringify(record()))).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

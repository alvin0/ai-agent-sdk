import { describe, expect, it } from 'vitest'
import { copilotCatalogRows, selectCopilotLiveModel } from '../helpers/copilot-live-models.ts'

function entry(id: string, extra: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    id, vendor: 'OpenAI', capabilities: { type: 'chat' }, supported_endpoints: ['/responses'],
    policy: { state: 'enabled' }, ...extra,
  }
}

describe('Copilot live fixture model selection', () => {
  const rows = copilotCatalogRows([
    entry('gpt-4o', { supported_endpoints: ['/chat/completions'] }),
    entry('gpt-6.1-sol', { supported_endpoints: ['/responses', '/chat/completions'] }),
    entry('gpt-6-luna'),
    entry('gpt-6-luna-decisions', { capabilities: { type: 'decisions' }, supported_endpoints: ['/v1/decisions'] }),
  ])

  it('defaults to gpt-6-luna and reports unavailable endpoints without a catalog fallback', () => {
    expect(selectCopilotLiveModel(rows, 'responses', {})).toMatchObject({ kind: 'selected', model: 'gpt-6-luna' })
    expect(selectCopilotLiveModel(rows, 'chat-completions', {}))
      .toEqual({ kind: 'skip', reason: 'gpt-6-luna has no catalog declaration for /chat/completions' })
    expect(selectCopilotLiveModel(rows.slice(0, 2), 'responses', {}))
      .toEqual({ kind: 'skip', reason: 'gpt-6-luna is absent from the account’s chat catalog' })
  })

  it('accepts explicitly selected newer OpenAI chat models on their declared endpoints', () => {
    expect(selectCopilotLiveModel(rows, 'chat-completions', { COPILOT_CHAT_MODEL: 'gpt-6.1-sol' }))
      .toMatchObject({ kind: 'selected', model: 'gpt-6.1-sol' })
    expect(selectCopilotLiveModel(rows, 'responses', { COPILOT_RESPONSES_MODEL: 'gpt-6.1-sol' }))
      .toMatchObject({ kind: 'selected', model: 'gpt-6.1-sol' })
    expect(selectCopilotLiveModel(rows, 'responses', { COPILOT_RESPONSES_MODEL: 'gpt-6-luna-decisions' }))
      .toMatchObject({ kind: 'skip' })
  })

  it.each(['gpt-4o', 'gpt-5.6-luna', 'o3', 'chatgpt-4o-latest'])('rejects older OpenAI override %s', model => {
    expect(() => selectCopilotLiveModel(rows, 'responses', { COPILOT_RESPONSES_MODEL: model }))
      .toThrow('Use gpt-6-luna or a newer OpenAI generation model')
    expect(() => selectCopilotLiveModel(rows, 'chat-completions', { COPILOT_CHAT_MODEL: model }))
      .toThrow('Use gpt-6-luna or a newer OpenAI generation model')
    expect(() => selectCopilotLiveModel(rows, 'chat-completions', { COPILOT_CHAT_NON_OPENAI_MODEL: model }))
      .toThrow('requires a non-OpenAI model')
  })

  it('checks a separately requested non-OpenAI model against its vendor, capability and endpoint', () => {
    const kimi = entry('kimi-k3-base', {
      vendor: 'Experimental',
      capabilities: { type: 'chat', family: 'kimi-k3-base', supports: { reasoning_effort: ['low', 'high'] } },
      supported_endpoints: ['/chat/completions'],
    })
    const model = { COPILOT_CHAT_NON_OPENAI_MODEL: 'kimi-k3-base' }
    expect(selectCopilotLiveModel(copilotCatalogRows([kimi]), 'chat-completions', model))
      .toEqual({ kind: 'selected', model: 'kimi-k3-base', supportsLowReasoningEffort: true })
    const disabled = copilotCatalogRows([{ ...kimi, policy: { state: 'disabled' } }])
    expect(selectCopilotLiveModel(disabled, 'chat-completions', model))
      .toMatchObject({ kind: 'skip' })
    expect(() => selectCopilotLiveModel(copilotCatalogRows([{ ...kimi, vendor: 'OpenAI' }]), 'chat-completions', model))
      .toThrow('requires a catalog-confirmed non-OpenAI model')
    expect(() => selectCopilotLiveModel(rows, 'chat-completions', { ...model, COPILOT_CHAT_MODEL: 'gpt-6-luna' }))
      .toThrow('Choose either')
    expect(() => selectCopilotLiveModel(copilotCatalogRows([kimi, kimi]), 'chat-completions', model))
      .toThrow('multiple chat entries')
  })
})

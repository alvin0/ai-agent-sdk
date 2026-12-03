import { afterEach, describe, expect, it, vi } from 'vitest'
import { createAgentRuntime } from '@alvin0/ai-agent-sdk-core'
import { assertLiveModelReachable, liveHooksModel } from '../helpers/live-hooks-model.ts'

afterEach(() => {
  vi.unstubAllEnvs()
  vi.unstubAllGlobals()
})

describe('live hooks model selection', () => {
  it('defaults to Codex and accepts a policy-compliant switch target', () => {
    vi.stubEnv('HOOKS_LIVE_PROVIDER', undefined)
    vi.stubEnv('HOOKS_LIVE_MODEL', undefined)
    const selection = liveHooksModel(undefined, { additionalModels: ['gpt-6-sol'] })
    expect(selection.label).toBe('codex/gpt-6-luna')
    expect(() => liveHooksModel(undefined, { additionalModels: ['gpt-5.4'] }))
      .toThrow('requires gpt-6-luna or newer')
  })

  it('reports the provider status and response body from one preflight request', async () => {
    vi.stubEnv('HOOKS_LIVE_PROVIDER', 'openai')
    vi.stubEnv('HOOKS_LIVE_MODEL', undefined)
    vi.stubEnv('OPENAI_API_KEY', 'fixture-api-key')
    const fetch = vi.fn(async () => new Response('{"error":{"message":"Cannot use fixture-api-key"}}', { status: 401 }))
    vi.stubGlobal('fetch', fetch)

    const selection = liveHooksModel()
    expect(selection.model).toBe('gpt-6-luna')
    await expect(assertLiveModelReachable(selection)).rejects.toThrow(
      'openai/gpt-6-luna: HTTP 401: {"error":{"message":"Cannot use [REDACTED]"}}',
    )
    expect(fetch).toHaveBeenCalledOnce()
  })

  it('installs the same provider in a composed runtime', async () => {
    vi.stubEnv('HOOKS_LIVE_PROVIDER', 'openai')
    vi.stubEnv('HOOKS_LIVE_MODEL', undefined)
    vi.stubEnv('OPENAI_API_KEY', 'fixture-api-key')
    const fetch = vi.fn(async () => new Response('{"error":{"message":"rate limited"}}', { status: 429 }))
    vi.stubGlobal('fetch', fetch)

    const selection = liveHooksModel()
    const runtime = await createAgentRuntime(selection.runtimeOptions)
    try {
      const session = runtime.agent({ id: 'hooks-preflight-fixture',
        model: { provider: selection.provider, id: selection.model }, mode: 'basic', instructions: 'Reply OK.' }).createSession()
      await session.run('Reply OK.').catch(() => undefined)
      expect(selection.assertNoProviderFailure).toThrow('HTTP 429: {"error":{"message":"rate limited"}}')
      expect(fetch).toHaveBeenCalledOnce()
    } finally {
      await runtime.close()
    }
  })

  it('rejects older OpenAI model overrides on each route while allowing Copilot non-OpenAI models', () => {
    vi.stubEnv('HOOKS_LIVE_MODEL', 'gpt-5.4')
    for (const provider of ['openai', 'codex', 'copilot']) {
      vi.stubEnv('HOOKS_LIVE_PROVIDER', provider)
      expect(() => liveHooksModel()).toThrow('requires gpt-6-luna or newer')
    }
    vi.stubEnv('HOOKS_LIVE_MODEL', 'fixture-copilot-model')
    expect(liveHooksModel().model).toBe('fixture-copilot-model')
  })
})

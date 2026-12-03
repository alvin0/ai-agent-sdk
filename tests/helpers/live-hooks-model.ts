import { existsSync } from 'node:fs'
import { createTextMessage, ModelRegistry, type AgentRuntimeOptions, type SdkLogger } from '@alvin0/ai-agent-sdk-core'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'
import type { StreamMiddleware } from '@alvin0/ai-agent-sdk-core/provider'
import { openAiAdapter } from '@alvin0/ai-agent-sdk-provider-openai'
import { codexNodeProviderPlugin, fileCodexCredentialStore, resolveCodexAuthPath } from '@alvin0/ai-agent-sdk-auth-node/codex'
import { copilotNodeProviderPlugin, resolveCopilotAuthPath } from '@alvin0/ai-agent-sdk-auth-node/copilot'

const DEFAULT_MODEL = 'gpt-6-luna'
const GPT_6_MODELS = ['gpt-6-luna', 'gpt-6-sol']
const silent = () => undefined
const logger: SdkLogger = {
  child: () => logger, trace: silent, debug: silent, info: silent, warn: silent, error: silent, fatal: silent,
}

function describeTransportError(error: unknown): string {
  if (error instanceof AggregateError) return error.errors.map(String).join('; ') || String(error)
  return String(error)
}

function assertModelPolicy(provider: string, model: string): void {
  const openAiId = /^(?:gpt|chatgpt|o\d|ft:|davinci|babbage|ada|curie|text-|code-|codex)/i.test(model)
  if (provider === 'copilot' && !openAiId) return
  const version = /^gpt-(\d+)(?:\.(\d+))?(?:-|$)/.exec(model)
  const newer = version !== null && (+version[1]! > 6 || (+version[1]! === 6 && Number(version[2]) > 0))
  if (GPT_6_MODELS.some(id => model === id || model.startsWith(id + '-')) || newer) return
  throw new Error(`HOOKS_LIVE_MODEL requires ${DEFAULT_MODEL} or newer OpenAI models (got ${model})`)
}

export function liveHooksModel(onRequest?: (body: string) => void, options?: {
  readonly model?: string
  readonly additionalModels?: readonly string[]
}) {
  // Codex serves generation in this project. Copilot is for embeddings and is
  // not expected to serve these chat scenarios.
  const provider = process.env.HOOKS_LIVE_PROVIDER ?? 'codex'
  if (provider !== 'openai' && provider !== 'codex' && provider !== 'copilot') {
    throw new Error(`Unknown HOOKS_LIVE_PROVIDER: ${provider}`)
  }
  const model = options?.model ?? process.env.HOOKS_LIVE_MODEL ?? DEFAULT_MODEL
  const models = [model, ...(options?.additionalModels ?? [])].map(id => {
    assertModelPolicy(provider, id)
    return { id }
  })
  const label = `${provider}/${model}`
  const key = process.env.OPENAI_API_KEY
  const codexPath = process.env.CODEX_AUTH_PATH || undefined
  const skipReason = provider === 'openai'
    ? (key?.trim() ? undefined : 'OPENAI_API_KEY is missing')
    : existsSync(provider === 'codex' ? resolveCodexAuthPath(codexPath) : resolveCopilotAuthPath())
      ? undefined : `${provider} credential file is missing`

  let failure: Error | undefined
  const recordFailure = (message: string) => {
    const safe = (key ? message.replaceAll(key, '[REDACTED]') : message)
      .replace(/\bsk-[\w*.-]+/g, '[REDACTED]')
    failure ??= new Error(`${label}: ${safe}`)
  }
  const assertNoProviderFailure = () => { if (failure) throw failure }
  const fetchWithDiagnostics: typeof fetch = async (input, init) => {
    assertNoProviderFailure()
    if (typeof init?.body === 'string') onRequest?.(init.body)
    try {
      const response = await fetch(input, init)
      if (!response.ok) {
        const body = await response.clone().text()
        recordFailure(`HTTP ${response.status}: ${body.slice(0, 4096)}`)
      }
      return response
    } catch (error) {
      const cause = error instanceof Error ? error.cause : undefined
      recordFailure(`transport failure: ${String(error)}${cause ? ` (${describeTransportError(cause)})` : ''}`)
      throw error
    }
  }
  const adapterOptions = {
    fetch: fetchWithDiagnostics, requestTimeoutMs: 45_000, streamIdleTimeoutMs: 45_000,
    defaultMaxTokens: 1024, retryPolicy: { mode: 'normal' as const, maxRetries: 0 },
  }
  const selectedPlugin = provider === 'codex'
    ? codexNodeProviderPlugin({ ...adapterOptions, id: provider, defaultModel: model,
      authStore: fileCodexCredentialStore(codexPath) })
    : provider === 'copilot'
      ? copilotNodeProviderPlugin({ ...adapterOptions, id: provider, defaultModel: model })
      : defineModelProviderPlugin({
        id: provider, routes: [provider], displayName: 'OpenAI',
        defaultModel: { provider, id: model },
        setup(registrar) {
          registrar.registerAdapter(openAiAdapter({ ...adapterOptions, apiKey: key!, models }))
          return undefined
        },
      })
  const observeStream: StreamMiddleware = async function* (_options, next) {
    assertNoProviderFailure()
    try {
      for await (const chunk of next()) {
        if (chunk.type === 'finish' && (chunk.reason.kind === 'error' || chunk.reason.kind === 'aborted')) {
          const { status, message } = chunk.reason.failure
          recordFailure(status === undefined ? message : `HTTP ${status}: ${message}`)
        }
        yield chunk
      }
    } catch (error) {
      recordFailure(String(error))
      throw error
    }
  }
  const plugin: typeof selectedPlugin = {
    ...selectedPlugin,
    setup(registrar) {
      const remove = registrar.use(observeStream)
      const dispose = selectedPlugin.setup(registrar)
      return () => { try { dispose?.() } finally { remove() } }
    },
  }
  const runtimeOptions: AgentRuntimeOptions = { providers: [plugin], defaultProvider: provider }

  function createRegistry() {
    const registry = new ModelRegistry()
    registry.install({ ...plugin, setup: registrar => plugin.setup({ ...registrar, logger } as typeof registrar) })
    return registry
  }

  async function assertLiveModelReachable(): Promise<void> {
    if (skipReason) throw new Error(`${label}: ${skipReason}`)
    const registry = createRegistry()
    for await (const chunk of registry.stream({
      provider, model, messages: [createTextMessage('Reply OK.')], maxTokens: 32,
      signal: AbortSignal.timeout(50_000),
    })) {
      if (chunk.type === 'finish' && (chunk.reason.kind === 'error' || chunk.reason.kind === 'aborted')) {
        const { status, message } = chunk.reason.failure
        recordFailure(status === undefined ? message : `HTTP ${status}: ${message}`)
      }
    }
    assertNoProviderFailure()
  }

  return { provider, model, label, runtimeOptions, createRegistry, available: !skipReason, skipReason,
    assertLiveModelReachable, assertNoProviderFailure }
}

export function assertLiveModelReachable(selection = liveHooksModel()): Promise<void> {
  return selection.assertLiveModelReachable()
}

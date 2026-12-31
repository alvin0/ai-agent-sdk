import { ModelError, type ModelAdapter, type ModelProviderPlugin } from '@alvin0/ai-agent-sdk-core'
import { defineModelProviderPlugin, type ModelTarget } from '@alvin0/ai-agent-sdk-core/provider'
import {
  createHttpProvider, createRuntimeHttpProvider, defineWireProtocol, endpointHeaders, FieldFallbackAdapter,
} from '@alvin0/ai-agent-sdk-provider-http'
import {
  createOpenAiChatCompletionsProtocol, openAiChatCompletionsProtocol,
} from '@alvin0/ai-agent-sdk-protocol-openai-chat-completions'
import { openAiResponsesProtocol } from '@alvin0/ai-agent-sdk-protocol-responses'
import type { OpenAiAdapterOptions, OpenAiCatalogModel } from './adapter-types.ts'
import { OpenAiDualApiAdapter, type OpenAiApi } from './dual-api.ts'
import { OPENAI_BASE_URL } from './constants.ts'
import { openAiRuntime, policy } from './runtime.ts'

type Captured = OpenAiAdapterOptions & {
  id?: string
  routes?: readonly string[]
  defaultModel?: string | ModelTarget
}
type Routes = { defaultApi: OpenAiApi; apis?: [string, OpenAiApi][]; responses: number[]; chat: number[] }
type Defaults = { api: OpenAiApi; family: 'openai'; displayName: string }
let defaults: Defaults | undefined

function base(): Defaults {
  return defaults ??= policy<Defaults>('generationDefaults')
}

function optional(value: unknown) { return value === undefined ? [] : [value] }

type Wire = ReturnType<typeof defineWireProtocol>
const definitions = new WeakMap<object, WeakMap<object, Wire>>()
let withoutTags: typeof openAiChatCompletionsProtocol | undefined

// Only built-in, immutable protocol constants are shared. The selected core owns
// the captured callbacks. Credentials, catalogs and transport settings stay local.
function registered(protocol: object) {
  const binding = openAiRuntime()
  let cache = definitions.get(binding)
  if (!cache) definitions.set(binding, cache = new WeakMap())
  let wire = cache.get(protocol)
  if (!wire) {
    wire = defineWireProtocol(protocol as Parameters<typeof defineWireProtocol>[0])
    cache.set(protocol, wire)
  }
  return wire
}

function cacheKey(options: Captured) {
  return policy<string | null>('generationKey', null, {
    promptCacheKey: () => options.promptCacheKey,
    compat: () => options.compat?.promptCacheKey,
    promptCaching: () => options.promptCaching === true,
    randomId: () => globalThis.crypto?.randomUUID?.() ?? 'sdk-' + Date.now().toString(36),
  })
}

function routes(api: Captured['api'], models: Captured['models']) {
  if (models === undefined && api === undefined) return { defaultApi: base().api } as Routes
  if (models != null && !Array.isArray(models)) throw new TypeError('models?.some is not a function')
  return policy<Routes>('generationRoutes', [api, models?.length], {
    id: i => models![i]!.id, api: i => optional(models![i]!.api),
  })
}

function hostname(value?: string) {
  if (value === undefined) return 'api.openai.com'
  try { return new URL(value).hostname } catch { return '' }
}

function wire(options: Captured, api: OpenAiApi, key: string | null) {
  const chat = policy<boolean>('generationIsChat', api)
  const tags = chat && policy<boolean>('generationThinkTags', null, {
    thinkTags: () => options.compat?.thinkTags, hostname: () => hostname(options.baseUrl),
  })
  const dialect = policy<object>('generationDialect', [api, key], {
    compat: name => optional(options.compat == null ? undefined : Reflect.get(options.compat, name)),
    store: () => optional(options.store),
  })
  if (!chat) return { dialect, protocol: openAiResponsesProtocol }
  const protocol = tags ? openAiChatCompletionsProtocol
    : withoutTags ??= createOpenAiChatCompletionsProtocol({ thinkTags: false })
  return { dialect, protocol }
}

function settings(options: Captured, models: readonly OpenAiCatalogModel[] | undefined) {
  const { organization, project } = options
  const standard = {
    ...(organization === undefined ? {} : { 'openai-organization': organization }),
    ...(project === undefined ? {} : { 'openai-project': project }),
  }
  const config: Record<string, unknown> = {
    baseUrl: options.baseUrl ?? OPENAI_BASE_URL,
    auth: { kind: 'bearer', token: options.apiKey, label: 'the `apiKey` option' },
    headers: endpointHeaders(options.headers, standard),
  }
  if (models !== undefined) config.models = models
  for (const field of [
    'path', 'query', 'body', 'transformRequest', 'requestLogger', 'responseLogger',
    'defaultMaxTokens', 'defaultContextWindow', 'streamIdleTimeoutMs', 'retryPolicy',
    'allowInsecureHttp', 'requestTimeoutMs', 'maxRequestBytes', 'maxResponseBytes',
    'maxResponseChunks', 'maxSseEvents', 'maxSseEventChars', 'maxErrorBodyBytes',
    'requestLoggerTimeoutMs', 'fetch',
  ] as const) {
    if (options[field] !== undefined) config[field] = options[field]
  }
  return config
}

function adapter(options: Captured, composed: boolean) {
  function build(key: string | null): ModelAdapter {
    const { api: defaultApi, models: catalog } = options
    const route = routes(defaultApi, catalog)
    function open(api: OpenAiApi, models?: readonly OpenAiCatalogModel[]) {
      const { dialect, protocol } = wire(options, api, key)
      const config = { displayName: options.displayName ?? base().displayName, dialect,
        protocol: composed ? registered(protocol) : protocol, ...settings(options, models) }
      if (composed) {
        return createRuntimeHttpProvider(config as unknown as Parameters<typeof createRuntimeHttpProvider>[0])
      }
      return createHttpProvider(config as unknown as Parameters<typeof createHttpProvider>[0])
    }
    if (!route.apis) return open(route.defaultApi, catalog)
    const select = (i: number) => catalog![i]!
    const primary = open('responses', route.responses.map(select))
    const secondary = open('chat-completions', route.chat.map(select))
    return new OpenAiDualApiAdapter(primary, secondary, new Map(route.apis), route.defaultApi)
  }
  const key = cacheKey(options)
  const primary = build(key)
  if (key === null) return primary
  return new FieldFallbackAdapter(primary, build(null), {
    isFieldRejection: error => error instanceof ModelError
      && policy<boolean>('generationFallback', [error.failure.status, error.message]),
  })
}

function plugin(options: Captured) {
  const { preferred, id } = policy<{ preferred: boolean; id: string }>('composition', null, {
    identified: () => 'id' in options || 'defaultModel' in options,
    credential: () => typeof options.apiKey,
    id: () => options.id,
  })
  const routes = Object.freeze([...(options.routes ?? [id])])
  const displayName = options.displayName ?? base().displayName
  if (!preferred) {
    const model = adapter(options, false)
    const setup: ModelProviderPlugin['setup'] = registrar => { registrar.registerAdapter(routes, model) }
    return Object.freeze({ id, displayName, setup })
  }
  const value = options.defaultModel
  const target = typeof value === 'string' ? Object.freeze(policy<ModelTarget>('defaultModel', [value, routes])) : value
  return defineModelProviderPlugin({
    id, family: base().family, displayName, routes,
    ...(target === undefined ? {} : { defaultModel: target }),
    setup(registrar) {
      const remove = registrar.registerAdapter(adapter(options, true))
      return () => { remove() }
    },
  })
}

export function generation<T>(operation: string, args: unknown[], _hooks: object): T {
  const options = args[0] as Captured
  return (operation === 'openAiAdapter' ? adapter(options, false) : plugin(options)) as T
}

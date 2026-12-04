import type { ModelAdapter } from '../contract/adapter.ts'
import type { CallConfig } from '../contract/call-config.ts'
import type { GenerateOptions } from '../contract/generate-options.ts'
import type {
  ModelCatalogSnapshot,
  ModelContext,
  ModelInfo,
  ModelModality,
  ResolvedModelInfo,
  RuntimeDefaults,
} from '../contract/model-info.ts'
import { ModelError, REGISTRY_ERROR_CODES } from '../errors/model-error.ts'
import { getRustRuntime } from '../internal/rust-runtime/index.ts'
import { freezeMessage, type Message } from '../message/message.ts'
import { deepFreeze } from '../primitives/freeze.ts'
import { rustModelMetadataIssue } from './model-metadata-policy.ts'

/**
 * SDK constant of last resort for context capacity: applied only when neither
 * the model, its route, nor {@link RuntimeDefaults.contextWindow} names one.
 */
export const DEFAULT_CONTEXT_WINDOW = 200_000

/**
 * SDK constant of last resort for accepted input: applied only when neither
 * the model, its route, nor {@link RuntimeDefaults.inputModalities} names one.
 * Every current modality, because an adapter that stays silent has made no
 * negative capability claim — see {@link ModelInfo.inputModalities}.
 */
export const DEFAULT_INPUT_MODALITIES = Object.freeze(['text', 'image', 'document'] as const)

export function validateCatalogModels(
  provider: string,
  models: readonly ModelInfo[],
  maxModels: number,
  maxBytes: number,
): ModelInfo[] {
  if (!Array.isArray(models)) {
    throw new ModelError(
      `route "${provider}" returned a catalog that is not an array`,
      REGISTRY_ERROR_CODES.INVALID_CATALOG,
    )
  }
  if (models.length > maxModels
    || serializedBytes(models, REGISTRY_ERROR_CODES.INVALID_CATALOG) > maxBytes) {
    throw new ModelError(
      `route "${provider}" catalog exceeds the configured registry limit`,
      REGISTRY_ERROR_CODES.INVALID_CATALOG,
    )
  }
  const seen = new Set<string>()
  return models.map((model) => {
    if (model.provider !== provider || typeof model.id !== 'string' || model.id.length === 0
      || typeof model.name !== 'string' || model.name.length === 0) {
      throw new ModelError(
        `route "${provider}" advertised a model entry with invalid identity`,
        REGISTRY_ERROR_CODES.INVALID_CATALOG,
      )
    }
    if (seen.has(model.id)) {
      throw new ModelError(
        `route "${provider}" advertised model "${model.id}" more than once`,
        REGISTRY_ERROR_CODES.INVALID_CATALOG,
      )
    }
    seen.add(model.id)
    return structuredClone(model)
  })
}

function invalidCatalogIdentity(snapshot: ModelCatalogSnapshot, provider: string): boolean {
  return typeof snapshot !== 'object' || snapshot === null
    || snapshot.provider?.id !== provider || typeof snapshot.provider.name !== 'string'
    || snapshot.provider.name.length === 0
}

export function validateModelCatalogSnapshot(
  provider: string,
  snapshot: ModelCatalogSnapshot,
  maxModels: number,
  maxBytes: number,
): ModelCatalogSnapshot {
  if (invalidCatalogIdentity(snapshot, provider)
    || !['static', 'fresh', 'empty', 'stale', 'unavailable'].includes(snapshot.state)
    || typeof snapshot.revision !== 'string' || snapshot.revision.length === 0
    || typeof snapshot.observedAt !== 'string' || !Number.isFinite(Date.parse(snapshot.observedAt))) {
    throw new ModelError(
      `route "${provider}" returned an invalid catalog snapshot`,
      REGISTRY_ERROR_CODES.INVALID_CATALOG,
    )
  }
  const models = validateCatalogModels(provider, snapshot.models, maxModels, maxBytes)
  return deepFreeze({ ...structuredClone(snapshot), provider: { ...snapshot.provider }, models })
}

function validateResolvedIdentity(provider: string, model: string, info: ResolvedModelInfo): void {
  if (info.provider !== provider || info.id !== model
    || typeof info.name !== 'string' || info.name.length === 0) {
    throw invalidModel(provider, model, 'mismatched identity')
  }
}

function validateContextCapacity(provider: string, model: string, info: ResolvedModelInfo): void {
  if (info.context !== undefined
    && (!Number.isSafeInteger(info.context.contextWindow) || info.context.contextWindow <= 0)) {
    throw invalidModel(provider, model, 'a non-positive context window')
  }
  if (info.defaultMaxTokens !== undefined
    && (!Number.isSafeInteger(info.defaultMaxTokens) || info.defaultMaxTokens <= 0)) {
    throw invalidModel(provider, model, 'a non-positive defaultMaxTokens')
  }
}

function validateContextPolicy(provider: string, model: string, info: ResolvedModelInfo): void {
  for (const value of [info.context?.maxContextWindow, info.context?.defaultContextWindow,
    info.context?.standardPriceInputTokens]) {
    if (value !== undefined && (!Number.isSafeInteger(value) || value <= 0)) {
      throw invalidModel(provider, model, 'invalid context policy')
    }
  }
}

function validateContextCeiling(provider: string, model: string, info: ResolvedModelInfo): void {
  if (info.context?.maxContextWindow !== undefined && (
    info.context.contextWindow > info.context.maxContextWindow
    || (info.context.defaultContextWindow ?? 0) > info.context.maxContextWindow
  )) throw invalidModel(provider, model, 'contextWindow above maxContextWindow')
}

function validateOutputCapacity(provider: string, model: string, info: ResolvedModelInfo): void {
  if (info.maxOutputTokens !== undefined
    && (!Number.isSafeInteger(info.maxOutputTokens) || info.maxOutputTokens <= 0)) {
    throw invalidModel(provider, model, 'a non-positive maxOutputTokens')
  }
  if (info.defaultMaxTokens !== undefined && info.maxOutputTokens !== undefined
    && info.defaultMaxTokens > info.maxOutputTokens) {
    throw invalidModel(provider, model, 'defaultMaxTokens above maxOutputTokens')
  }
}

function validateInputHeadroom(provider: string, model: string, info: ResolvedModelInfo): void {
  if (info.context !== undefined && info.defaultMaxTokens !== undefined
    && info.defaultMaxTokens >= info.context.contextWindow) {
    throw invalidModel(provider, model, 'no input headroom')
  }
  if (info.context !== undefined && info.maxOutputTokens !== undefined
    && info.maxOutputTokens >= (info.context.maxContextWindow ?? info.context.contextWindow)) {
    throw invalidModel(provider, model, 'no input headroom')
  }
}

export function normalizeResolvedModelInfo(
  provider: string,
  model: string,
  info: ResolvedModelInfo,
  options: { maxBytes: number; defaults?: RuntimeDefaults },
): ResolvedModelInfo {
  const { maxBytes, defaults = {} } = options
  validateResolvedMetadata(provider, model, info)
  // Fill what the adapter left silent, in priority order: the route/model
  // already spoke through `info` above, so only a genuine gap reaches here —
  // the runtime's own defaults, then the SDK's last-resort constant. Neither
  // ever overrides a fact the adapter actually declared.
  const contextWindow = info.context?.contextWindow ?? defaults.contextWindow ?? DEFAULT_CONTEXT_WINDOW
  const inputModalities = info.inputModalities ?? defaults.inputModalities ?? DEFAULT_INPUT_MODALITIES
  const normalized = deepFreeze(structuredClone({
    ...info,
    context: { ...info.context, contextWindow },
    inputModalities: [...inputModalities],
    ...(info.outputModalities === undefined ? {} : { outputModalities: [...info.outputModalities] }),
    ...(info.nativeTools === undefined ? {} : { nativeTools: [...info.nativeTools] }),
  }))
  if (serializedBytes(normalized, REGISTRY_ERROR_CODES.INVALID_MODEL_INFO) > maxBytes) {
    throw new ModelError(
      `route "${provider}" model metadata exceeds the configured registry limit`,
      REGISTRY_ERROR_CODES.INVALID_MODEL_INFO,
    )
  }
  return normalized
}

function validateResolvedMetadata(provider: string, model: string, info: ResolvedModelInfo): void {
  const issue = rustModelMetadataIssue(provider, model, info)
  if (issue !== undefined) {
    if (issue !== null) throw invalidModel(provider, model, issue)
    return
  }

  validateResolvedIdentity(provider, model, info)
  validateContextCapacity(provider, model, info)
  validateContextPolicy(provider, model, info)
  validateContextCeiling(provider, model, info)
  validateOutputCapacity(provider, model, info)
  validateInputHeadroom(provider, model, info)
  validateReasoning(provider, model, info)
  validateCapabilities(provider, model, info)
}

/** Structural check only: `reasoning` is advisory display metadata, never a dispatch gate. */
function validateReasoning(provider: string, model: string, info: ResolvedModelInfo): void {
  if (info.reasoning === undefined) return
  const ids = info.reasoning.efforts.map(effort => effort.id)
  if (ids.length === 0 || new Set(ids).size !== ids.length
    || info.reasoning.efforts.some(effort =>
      typeof effort.id !== 'string' || effort.id.length === 0
      || typeof effort.name !== 'string' || effort.name.length === 0)) {
    throw invalidModel(provider, model, 'empty or duplicated reasoning efforts')
  }
}

function validateCapabilities(provider: string, model: string, info: ResolvedModelInfo): void {
  for (const [label, values] of [
    ['input modalities', info.inputModalities],
    ['output modalities', info.outputModalities],
    ['native tools', info.nativeTools],
  ] as const) {
    if (values !== undefined
      && (new Set(values).size !== values.length
        || values.some(value => typeof value !== 'string' || value.length === 0))) {
      throw invalidModel(provider, model, `invalid ${label}`)
    }
  }
}

function invalidModel(provider: string, model: string, reason: string): ModelError {
  return new ModelError(
    `route "${provider}" resolved model "${model}" with ${reason}`,
    REGISTRY_ERROR_CODES.INVALID_MODEL_INFO,
  )
}

/**
 * The output cap a request carries when its caller names none.
 *
 * The model's (or runtime's) default is advice, not a demand: it is held to
 * the model's output ceiling, and one the context window cannot hold with
 * input to spare is not sent at all, leaving the cap to the provider. Only a
 * caller's explicit `maxTokens` is refused for not fitting.
 * @param info - the resolved model.
 * @param defaults - runtime defaults, consulted after the model's own default.
 * @param contextWindow - the window the request will run in, when known.
 * @returns the cap to send, or undefined to send none.
 */
export function defaultOutputTokens(
  info: Pick<ResolvedModelInfo, 'defaultMaxTokens' | 'maxOutputTokens'>,
  defaults: RuntimeDefaults,
  contextWindow: number | undefined,
): number | undefined {
  const requested = info.defaultMaxTokens ?? defaults.maxTokens
  if (requested === undefined) return undefined
  // A defined first read controls the original second read, even for scripted metadata getters.
  const hasCeiling = info.maxOutputTokens !== undefined
  const ceiling = hasCeiling ? info.maxOutputTokens : undefined
  return outputCap(requested, ceiling, contextWindow, hasCeiling)
}

function outputCap(
  requested: number, ceiling: number | undefined, context: number | undefined, hasCeiling: boolean,
): number | undefined {
  const runtime = getRustRuntime()
  if (runtime !== undefined && canPlanOutput(requested, ceiling, context, hasCeiling)) {
    const cap = runtime.modelDefaultOutput(requested, ceiling ?? Infinity, context ?? Infinity)
    return cap === Infinity ? undefined : cap
  }
  const capped = hasCeiling ? Math.min(requested, ceiling!) : requested
  return context !== undefined && capped >= context ? undefined : capped
}

function canPlanOutput(
  requested: number, ceiling: number | undefined, context: number | undefined, hasCeiling: boolean,
): boolean {
  return Number.isFinite(requested) && (!hasCeiling || Number.isFinite(ceiling))
    && (context === undefined || Number.isFinite(context))
}

function tokenLimitExceeded(requested: number, limit: number, reserveInput: boolean): boolean {
  const runtime = getRustRuntime()
  if (runtime !== undefined && typeof requested === 'number' && typeof limit === 'number') {
    return runtime.modelTokenLimitExceeded(requested, limit, reserveInput)
  }
  return reserveInput ? requested >= limit : requested > limit
}

function resolvedCallConfig(config: CallConfig, reasoningEffort: CallConfig['reasoningEffort'],
  maxTokens: number | undefined): CallConfig {
  return {
    provider: config.provider,
    model: config.model,
    ...(reasoningEffort === undefined ? {} : { reasoningEffort }),
    ...(config.temperature === undefined ? {} : { temperature: config.temperature }),
    ...(config.topP === undefined ? {} : { topP: config.topP }),
    ...(maxTokens === undefined ? {} : { maxTokens }),
    ...(config.stop === undefined ? {} : { stop: [...config.stop] }),
    ...(config.contextWindow === undefined ? {} : { contextWindow: config.contextWindow }),
    ...(config.inputModalities === undefined ? {} : { inputModalities: [...config.inputModalities] }),
  }
}

function validateCallContext(info: ResolvedModelInfo, context: ModelContext | undefined): void {
  if (context !== undefined && context.maxContextWindow !== undefined
    && tokenLimitExceeded(context.contextWindow, context.maxContextWindow, false)) {
    throw new ModelError(
      `model "${info.id}" on route "${info.provider}" was asked for a ${context.contextWindow}-token `
      + `context window, above its ${context.maxContextWindow}-token technical ceiling`,
      REGISTRY_ERROR_CODES.INVALID_MODEL_INFO,
    )
  }
}

function validateCallOutput(info: ResolvedModelInfo, context: ModelContext | undefined,
  maxTokens: number | undefined): void {
  if (maxTokens !== undefined && info.maxOutputTokens !== undefined
    && tokenLimitExceeded(maxTokens, info.maxOutputTokens, false)) {
    throw new ModelError(
      `model "${info.id}" on route "${info.provider}" supports at most `
      + `${info.maxOutputTokens} output tokens, received ${maxTokens}`,
      REGISTRY_ERROR_CODES.OUTPUT_TOKEN_LIMIT_EXCEEDED,
    )
  }
  if (maxTokens !== undefined && context !== undefined
    && tokenLimitExceeded(maxTokens, context.contextWindow, true)) {
    throw new ModelError(
      `model "${info.id}" on route "${info.provider}" cannot reserve ${maxTokens} output tokens `
      + `inside its ${context.contextWindow}-token combined context window`,
      REGISTRY_ERROR_CODES.OUTPUT_TOKEN_LIMIT_EXCEEDED,
    )
  }
}

export function resolveCallWithModelInfo(
  config: CallConfig,
  info: ResolvedModelInfo,
  defaults: RuntimeDefaults = {},
): {
  readonly config: CallConfig
  readonly context: ModelContext | undefined
  readonly inputModalities: readonly ModelModality[] | undefined
} {
  // Pass-through: the registry neither validates a caller's effort against
  // `info.reasoning` nor materializes one the caller omitted. An unsupported
  // value is the provider's call to make, at dispatch, in its own error shape.
  const reasoningEffort = config.reasoningEffort
  // Agent tier (1) wins over whatever normalizeResolvedModelInfo already
  // resolved (model/route/runtime-defaults/SDK-constant, tiers 2-5) — same
  // precedence rule as maxTokens below, just one tier higher since the model
  // itself never names an override for its own capacity.
  const context = config.contextWindow === undefined || info.context === undefined
    ? info.context
    : { ...info.context, contextWindow: config.contextWindow }
  validateCallContext(info, context)
  const inputModalities = config.inputModalities ?? info.inputModalities
  // maxTokens has no SDK-constant tier: unlike context/modalities, an unset
  // output cap is not sent at all rather than defaulted (see RuntimeDefaults).
  const maxTokens = config.maxTokens ?? defaultOutputTokens(info, defaults, context?.contextWindow)
  validateCallOutput(info, context, maxTokens)
  return {
    config: resolvedCallConfig(config, reasoningEffort, maxTokens),
    context,
    inputModalities,
  }
}

export function projectReplayForAdapter(
  options: GenerateOptions,
  adapter: ModelAdapter,
  registeredAdapter: (provider: string) => ModelAdapter | undefined,
): GenerateOptions {
  const messages: Message[] = options.messages.map((message) => {
    const source = message.source
    if (message.role !== 'assistant' || source.kind !== 'model'
      || source.replayState === undefined || registeredAdapter(source.provider) === adapter) {
      return message
    }
    return freezeMessage({
      ...message,
      source: { kind: 'model', provider: source.provider, model: source.model },
    })
  })
  if (messages.every((message, index) => message === options.messages[index])) return options
  return { ...options, messages }
}

function serializedBytes(value: unknown, code: string): number {
  let encoded: string | undefined
  try { encoded = JSON.stringify(value) }
  catch (error) {
    throw new ModelError('adapter model metadata must be JSON-serializable', code, { cause: error })
  }
  if (encoded === undefined) {
    throw new ModelError('adapter model metadata must be JSON-serializable', code)
  }
  return new TextEncoder().encode(encoded).byteLength
}

import type { InstalledCatalog } from '../model-catalog/installed.ts'
import { rememberPlans, type ProviderPlan } from '../../runtime/registry-plan.ts'
import { captureCodeProvider } from '../../agent/tool/code-mode.ts'
import { compositionPolicy, scalar } from '../../internal/rust-host/composition.ts'
import { arrayData, objectValue, optionalAbortSignal, ownData } from '../common/data.ts'
import { invalidPreflight } from '../common/errors.ts'
import { COMPOSITION_LIMITS } from '../common/config.ts'
import { captureOpenSpan, captureProcessors, captureRedactors } from '../observation/extensions.ts'
import { preflightRuntimeCapabilities, type RuntimeCapabilityPlan } from '../preflight.ts'
import { knownDefinition } from '../provider/definition-host.ts'
import type { ProviderMetadata, ComposableModelProviderPlugin } from '../provider/types.ts'
import type { CapturedRuntimeOwnerOptions } from './config.ts'

type Defaults = {
  startupTimeoutMs: number
  closeTimeoutMs: number
  mode: string
  installed: (ProviderPlan & InstalledCatalog) | null
}

function object(input: unknown, observation: boolean) {
  const value = objectValue(input)
  const keys = Reflect.ownKeys(value).map(key => typeof key === 'string' ? key : null)
  compositionPolicy('runtimeKeys', { keys, observation })
  return value
}

function timeout(parent: object, key: string) {
  const value = ownData(parent, key, false)
  if (value !== undefined) compositionPolicy('runtimeBound', scalar(value))
  return value
}

function observationPrefix(input: unknown) {
  if (input === undefined) return undefined
  const source = object(input, true)
  const mode = ownData(source, 'mode', false)
  const content = ownData(source, 'content', false)
  const minimumLogLevel = ownData(source, 'minimumLogLevel', false)
  const includeErrorStacks = ownData(source, 'includeErrorStacks', false)
  compositionPolicy('runtimeDelivery', { mode: scalar(mode), content: scalar(content),
    minimumLogLevel: scalar(minimumLogLevel), includeErrorStacks: scalar(includeErrorStacks) })
  const exporters = ownData(source, 'exporters', false)
  const processors = captureProcessors(ownData(source, 'processors', false))
  const redactors = captureRedactors(ownData(source, 'redactors', false))
  const openSpan = captureOpenSpan(source, ownData(source, 'openSpan', false))
  return { source, exporters, fields: { mode, content, minimumLogLevel, includeErrorStacks,
    processors: processors.length ? processors : undefined, redactors: redactors.length ? redactors : undefined,
    openSpan } }
}

function observationBounds(source?: object) {
  if (!source) return
  return {
    maxQueueEvents: timeout(source, 'maxQueueEvents'),
    maxQueueBytes: timeout(source, 'maxQueueBytes'),
    maxBatchEvents: timeout(source, 'maxBatchEvents'),
    maxBatchBytes: timeout(source, 'maxBatchBytes'),
    flushTimeoutMs: timeout(source, 'flushTimeoutMs'),
    shutdownTimeoutMs: timeout(source, 'shutdownTimeoutMs'),
  }
}

function freeze<T>(fields: object) {
  return Object.freeze(Object.fromEntries(Object.entries(fields).filter(([, v]) => v !== undefined))) as T
}

function capture(input: unknown) {
  const source = object(input, false)
  const observation = observationPrefix(ownData(source, 'observability', false))
  const experimentalCodeMode = captureCodeProvider(ownData(source, 'experimentalCodeMode', false))
  const defaultProvider = ownData(source, 'defaultProvider', false)
  const signal = optionalAbortSignal(ownData(source, 'signal', false))
  const resource = ownData(source, 'resource', false)
  const bounds = observationBounds(observation?.source)
  const providers = ownData(source, 'providers')
  const closeTimeoutMs = timeout(source, 'closeTimeoutMs')
  const startupTimeoutMs = timeout(source, 'startupTimeoutMs')
  const diagnosticMaxEvents = timeout(source, 'diagnosticMaxEvents')
  const diagnosticMaxBytes = timeout(source, 'diagnosticMaxBytes')
  return { fields: { providers, experimentalCodeMode, defaultProvider, signal, resource, closeTimeoutMs,
    startupTimeoutMs, diagnosticMaxEvents, diagnosticMaxBytes }, observation, bounds }
}

function materialize(input: ReturnType<typeof capture>, defaults: Defaults) {
  const { fields, observation, bounds } = input
  const observability = freeze({ ...observation?.fields,
    mode: observation?.fields.mode ?? defaults.mode, exporters: observation?.exporters ?? [], ...bounds })
  return freeze<CapturedRuntimeOwnerOptions>({ ...fields, observability,
    startupTimeoutMs: fields.startupTimeoutMs ?? defaults.startupTimeoutMs,
    closeTimeoutMs: fields.closeTimeoutMs ?? defaults.closeTimeoutMs })
}

export function captureRuntimeOwnerOptions(input: unknown): CapturedRuntimeOwnerOptions {
  return materialize(capture(input), compositionPolicy<Defaults>('runtimeStart', null))
}

function pluginList(input: unknown) {
  try { return arrayData(input, COMPOSITION_LIMITS.providers) as readonly ComposableModelProviderPlugin[] }
  catch { throw invalidPreflight() }
}

function declarations({ fields, observation }: ReturnType<typeof capture>) {
  if (fields.signal !== undefined || fields.defaultProvider !== undefined || observation?.exporters != null) return
  return pluginList(fields.providers)
}

function issued(sources: readonly ComposableModelProviderPlugin[]) {
  const records: ProviderMetadata[] = []
  for (const source of sources) {
    const record = knownDefinition(source)
    if (!record) return
    records.push(record)
  }
  return Object.freeze(records)
}

function installedPlan(plan: ProviderPlan, metadata: readonly ProviderMetadata[],
  sources: readonly ComposableModelProviderPlugin[]) {
  const providers = metadata.map((row, index) => {
    const plugin = sources[index]!
    const method = plugin.setup
    const setup: typeof method = registrar => Reflect.apply(method, plugin, [registrar])
    return Object.freeze({ ...row, setup })
  })
  return Object.freeze<RuntimeCapabilityPlan>({
    selection: Object.freeze({ providers: metadata }), providers: rememberPlans(Object.freeze(providers), plan),
    embeddingProviders: Object.freeze([]), exporters: Object.freeze([]),
  })
}

/** Decide immutable declarations before capturing any setup function. Foreign plugins
 * and cancellation retain the ordered identity and method passes of preflight. */
export function prepareOwner(input: unknown) {
  const captured = capture(input)
  const { providers, defaultProvider, signal } = captured.fields
  const sources = declarations(captured)
  const records = sources && issued(sources)
  const defaults = compositionPolicy<Defaults>('runtimeStart', records ?? null)
  const options = materialize(captured, defaults)
  const plan = defaults.installed && records && sources
    ? installedPlan(defaults.installed, records, sources)
    : preflightRuntimeCapabilities(sources ?? providers, options.observability.exporters, defaultProvider, signal)
  return { options, plan, catalog: defaults.installed }
}

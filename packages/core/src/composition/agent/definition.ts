import {
  bindCodeMode, captureAgentCodeMode, codeModeField, type ExperimentalCodeModeProvider,
} from '../../agent/tool/code-mode.ts'
import type { ExperimentalCodeModeConfig } from '../../agent/tool/code-mode.ts'
import { defineAgent, type DefinedAgent } from '../../agent/define/definition.ts'
import { ReasoningEffortId } from '../../primitives/brand.ts'
import { objectValue, ownData } from '../common/data.ts'
import { captureModelTarget, resolveAgentModel } from '../provider/model-selection.ts'
import type { ModelTarget, ProviderSelection } from '../provider/types.ts'
import type {
  RuntimeAgentBindingInput, RuntimeAgentDefinition, RuntimeAgentDefinitionInput,
} from './types.ts'
import { captureToolDefinitions } from '../../agent/tool/capture.ts'
import { captureToolSources } from '../tool-source/definition.ts'
import type { CapturedToolSource } from '../tool-source/types.ts'
import { captureNativeTools, captureToolChoice } from './native-tools.ts'
import { captureMemoryBinding } from '../memory/definition.ts'
import type { CapturedMemoryBinding } from '../memory/types.ts'
import { captureRuntimeSkillSources } from '../skill-provider/definition.ts'
import { captureLifecycleHookOptions, captureRuntimeContextSections } from './policy.ts'
import type { AgentCompactionConfig, AgentCompactionOptions } from '../../agent/memory/compaction-config.ts'
import { assertAgentIdentitySnapshot } from '../identity/agent.ts'
import type { ModelModality } from '../../contract/index.ts'

const KEYS = new Set(['id', 'name', 'description', 'model', 'instructions', 'effort', 'maxTokens', 'mode',
  'contextWindow', 'inputModalities',
  'tools', 'nativeTools', 'toolChoice', 'outputFormat', 'toolSources', 'skills', 'allowedSkillIds', 'memory',
  'contextSections', 'compaction', 'experimentalCodeMode', 'lifecycleHooks',
  'maxTurns', 'maxToolCalls', 'commentary', 'providerOptions'])

export interface BoundRuntimeAgentDefinition {
  readonly lifecycleHooks?: NonNullable<RuntimeAgentDefinitionInput['lifecycleHooks']>
  readonly experimentalCodeMode?: NonNullable<RuntimeAgentDefinitionInput['experimentalCodeMode']>
  readonly model: ModelTarget
  readonly effort?: ReturnType<typeof ReasoningEffortId>
  readonly maxTokens?: number
  readonly legacy: DefinedAgent
  readonly toolSources: readonly CapturedToolSource[]
  readonly memory?: CapturedMemoryBinding
}

/** Validate and detach one reusable runtime definition without resolving a live provider. */
export function defineRuntimeAgentDefinition(input: RuntimeAgentDefinitionInput): RuntimeAgentDefinition {
  const target = captureAuthorTarget(input)
  const selection: ProviderSelection = Object.freeze({ providers: Object.freeze([Object.freeze({
    id: 'definition-author', displayName: 'Definition author', family: 'definition-author',
    routes: Object.freeze([target.provider]), defaultModel: target,
  })]) })
  const bound = bindRuntimeAgentDefinition(input, selection, undefined, true)
  const legacy = bound.legacy
  return Object.freeze({ id: legacy.id, name: legacy.name,
    ...(legacy.description === undefined ? {} : { description: legacy.description }),
    ...codeModeField(bound.experimentalCodeMode),
    model: target, instructions: legacy.instructions,
    ...(bound.effort === undefined ? {} : { effort: bound.effort }),
    ...(bound.maxTokens === undefined ? {} : { maxTokens: bound.maxTokens }),
    ...(legacy.contextWindow === undefined ? {} : { contextWindow: legacy.contextWindow }),
    ...(legacy.inputModalities === undefined ? {} : { inputModalities: legacy.inputModalities }),
    mode: legacy.mode, tools: legacy.tools, nativeTools: legacy.nativeTools,
    ...(legacy.toolChoice === undefined ? {} : { toolChoice: legacy.toolChoice }),
    ...(legacy.outputFormat === undefined ? {} : { outputFormat: legacy.outputFormat }),
    toolSources: bound.toolSources, skills: legacy.skills,
    ...(legacy.skillIds === undefined ? {} : { allowedSkillIds: legacy.skillIds }),
    ...(bound.memory === undefined ? {} : { memory: bound.memory }),
    ...captureLifecycleHookOptions(bound.lifecycleHooks),
    compaction: compactionInput(legacy.compaction), maxTurns: legacy.maxTurns,
    maxToolCalls: legacy.maxToolCalls, commentary: legacy.commentary })
}

export function cloneRuntimeAgentDefinition(
  sourceValue: RuntimeAgentDefinition,
  overridesValue: Partial<Omit<RuntimeAgentDefinitionInput, 'id'>> & { readonly id: string },
): RuntimeAgentDefinition {
  const source = objectValue(sourceValue), overrides = objectValue(overridesValue)
  if (Reflect.ownKeys(overrides).some(key => typeof key !== 'string' || !KEYS.has(key))) {
    throw new TypeError('Runtime agent overrides contain unsupported fields')
  }
  const merged: Record<string, unknown> = Object.create(null) as Record<string, unknown>
  for (const key of KEYS) {
    const override = ownData(overrides, key, false)
    const value = override === undefined ? ownData(source, key, false) : override
    if (value !== undefined) merged[key] = value
  }
  if (ownData(overrides, 'id', false) === undefined) throw new TypeError('Runtime agent clone requires an id')
  return defineRuntimeAgentDefinition(merged as unknown as RuntimeAgentDefinitionInput)
}

interface CapturedBindingOptions {
  readonly effort: BoundRuntimeAgentDefinition['effort']
  readonly maxTokens: number | undefined
  readonly contextWindow: number | undefined
  readonly inputModalities: readonly ModelModality[] | undefined
  readonly tools: ReturnType<typeof captureToolDefinitions> | undefined
  readonly nativeTools: ReturnType<typeof captureNativeTools>
  readonly memory: CapturedMemoryBinding | undefined
  readonly skills: ReturnType<typeof captureRuntimeSkillSources> | undefined
  readonly contextSections: ReturnType<typeof captureRuntimeContextSections>
  readonly providerOptions: ReturnType<typeof captureProviderOptions>
  readonly toolChoice: ReturnType<typeof captureToolChoice>
}

function assertBindingIdentity(values: Record<string, unknown>, captured: CapturedBindingOptions): void {
  const { tools, nativeTools, skills } = captured
  assertAgentIdentitySnapshot({ ...(tools === undefined ? {} : { tools }), nativeTools,
    ...(skills === undefined ? {} : { skills }), ...(values.allowedSkillIds === undefined ? {} : {
      allowedSkillIds: values.allowedSkillIds as readonly string[],
    }) })
}

function legacyIdentityFields(values: Record<string, unknown>) {
  return {
    id: values.id as string,
    ...(values.name === undefined ? {} : { name: values.name as string }),
    ...(values.description === undefined ? {} : { description: values.description as string }),
  }
}

function legacyModelFields(captured: CapturedBindingOptions) {
  const { effort, maxTokens, contextWindow, inputModalities } = captured
  return {
    // Legacy definitions require a value; the runtime session override below preserves omission.
    effort: effort ?? 'medium',
    ...(maxTokens === undefined ? {} : { maxTokens }),
    ...(contextWindow === undefined ? {} : { contextWindow }),
    ...(inputModalities === undefined ? {} : { inputModalities }),
  }
}

function legacyCapabilityFields(values: Record<string, unknown>, captured: CapturedBindingOptions) {
  const { tools, nativeTools, skills, toolChoice, contextSections } = captured
  return {
    ...(values.mode === undefined ? {} : { mode: values.mode as NonNullable<RuntimeAgentBindingInput['mode']> }),
    ...(tools === undefined ? {} : { tools }),
    ...(nativeTools.length === 0 ? {} : { nativeTools }),
    ...(skills === undefined ? {} : { skills: skills as DefinedAgent['skills'] }),
    ...(values.allowedSkillIds === undefined ? {} : { skillIds: values.allowedSkillIds as readonly string[] }),
    ...(toolChoice === undefined ? {} : { toolChoice }),
    ...(contextSections === undefined ? {} : { contextSections }),
    ...(values.outputFormat === undefined ? {} : {
      outputFormat: values.outputFormat as NonNullable<RuntimeAgentBindingInput['outputFormat']>,
    }),
  }
}

function legacyRunFields(values: Record<string, unknown>, providerOptions: CapturedBindingOptions['providerOptions']) {
  return {
    ...(values.compaction === undefined ? {} : {
      compaction: values.compaction as NonNullable<RuntimeAgentBindingInput['compaction']>,
    }),
    ...(values.maxTurns === undefined ? {} : { maxTurns: values.maxTurns as number | 'auto' }),
    ...(values.maxToolCalls === undefined ? {} : { maxToolCalls: values.maxToolCalls as number | 'auto' }),
    ...(values.commentary === undefined ? {} : {
      commentary: values.commentary as NonNullable<RuntimeAgentBindingInput['commentary']>,
    }),
    ...(providerOptions === undefined ? {} : { providerOptions }),
  }
}

function createLegacyDefinition(values: Record<string, unknown>, target: ModelTarget,
  captured: CapturedBindingOptions, config?: ExperimentalCodeModeConfig): DefinedAgent {
  return defineAgent({
    ...codeModeField(config),
    ...legacyIdentityFields(values),
    provider: target.provider, model: target.id,
    ...legacyModelFields(captured),
    instructions: values.instructions as string,
    ...legacyCapabilityFields(values, captured),
    ...legacyRunFields(values, captured.providerOptions),
  })
}

function captureEffort(values: Record<string, unknown>): BoundRuntimeAgentDefinition['effort'] {
  if (values.effort !== undefined
    && typeof values.effort !== 'string') throw new TypeError('Runtime agent effort must be a string')
  return values.effort === undefined ? undefined : ReasoningEffortId(values.effort)
}

/** Capture one runtime definition and resolve its immutable target before any model operation. */
export function bindRuntimeAgentDefinition(
  input: RuntimeAgentBindingInput,
  selection: ProviderSelection, provider?: ExperimentalCodeModeProvider, authoring = false,
): BoundRuntimeAgentDefinition {
  const source = objectValue(input)
  if (Reflect.ownKeys(source).some(key => typeof key !== 'string' || !KEYS.has(key))) {
    throw new TypeError('Runtime agent definition contains unsupported fields')
  }
  const values = Object.fromEntries([...KEYS].map(key => [key, ownData(source, key, false)])) as Record<string, unknown>
  const target = resolveAgentModel(selection, values.model)
  const effort = captureEffort(values)
  const maxTokens = values.maxTokens as number | undefined
  const contextWindow = values.contextWindow as number | undefined
  const inputModalities = values.inputModalities as readonly ModelModality[] | undefined
  const tools = values.tools === undefined ? undefined : captureToolDefinitions(values.tools)
  const toolSources = captureToolSources(values.toolSources)
  const nativeTools = captureNativeTools(values.nativeTools)
  const toolChoice = captureToolChoice(values.toolChoice)
  const memory = values.memory === undefined ? undefined : captureMemoryBinding(values.memory)
  const skills = values.skills === undefined ? undefined : captureRuntimeSkillSources(values.skills)
  const contextSections = captureRuntimeContextSections(values.contextSections)
  const providerOptions = captureProviderOptions(values.providerOptions)
  const captured = { effort, maxTokens, contextWindow, inputModalities, tools, nativeTools,
    memory, skills, contextSections, providerOptions, toolChoice }
  assertBindingIdentity(values, captured)
  const experimentalCodeMode = captureAgentCodeMode(values.experimentalCodeMode)
  const config = authoring ? undefined : bindCodeMode(provider, experimentalCodeMode)
  const legacy = createLegacyDefinition(values, target, captured, config)
  return Object.freeze({ model: target, ...codeModeField(experimentalCodeMode),
    ...(effort === undefined ? {} : { effort }),
    ...(maxTokens === undefined ? {} : { maxTokens }), legacy, toolSources,
    ...(memory === undefined ? {} : { memory }),
    ...captureLifecycleHookOptions(values.lifecycleHooks) })
}

/** Capture `providerOptions.headers`/`.body`, rejecting anything not a plain record. */
function captureProviderOptions(value: unknown): { headers?: Record<string, string>; body?: Record<string,
  unknown> } | undefined {
  if (value === undefined) return undefined
  const source = objectValue(value)
  const headers = ownData(source, 'headers', false)
  const body = ownData(source, 'body', false)
  if (headers !== undefined) {
    const record = objectValue(headers)
    for (const entry of Object.values(record)) {
      if (typeof entry !== 'string') throw new TypeError('agent providerOptions.headers values must be strings')
    }
  }
  const result: { headers?: Record<string, string>; body?: Record<string, unknown> } = {}
  if (headers !== undefined) result.headers = { ...(headers as Record<string, string>) }
  if (body !== undefined) result.body = { ...(objectValue(body) as Record<string, unknown>) }
  return result
}

function captureAuthorTarget(input: RuntimeAgentDefinitionInput): ModelTarget {
  const source = objectValue(input)
  if (Reflect.ownKeys(source).some(key => typeof key !== 'string' || !KEYS.has(key))) {
    throw new TypeError('Runtime agent definition contains unsupported fields')
  }
  return captureModelTarget(ownData(source, 'model'), false)
}

function compactionInput(value: AgentCompactionConfig | false): AgentCompactionOptions | false {
  if (value === false) return false
  return Object.freeze({ auto: value.auto,
    ...(value.maxInputTokens === undefined ? {} : { maxInputTokens: value.maxInputTokens }),
    thresholdRatio: value.thresholdRatio,
    ...(value.retainRatio === undefined ? {} : { retainRatio: value.retainRatio }),
    ...(value.retainTokens === undefined ? {} : { retainTokens: value.retainTokens }),
    ...(value.summarizationProvider === undefined ? {} : { summarizationProvider: value.summarizationProvider }),
    ...(value.summarizationModel === undefined ? {} : { summarizationModel: value.summarizationModel }),
    ...(value.summarizationEffort === undefined ? {} : { summarizationEffort: value.summarizationEffort }),
    maxSummaryTokens: value.maxSummaryTokens, compactionRetries: value.compactionRetries,
    maxOverflowRetries: value.maxOverflowRetries, maxSummaryInputChars: value.maxSummaryInputChars,
    maxSummaryRequestChars: value.maxSummaryRequestChars, maxSummaryRequestBytes: value.maxSummaryRequestBytes,
    maxSummaryResponseBytes: value.maxSummaryResponseBytes, maxSummaryStreamEvents: value.maxSummaryStreamEvents,
    ...(value.summaryTimeoutMs === undefined ? {} : { summaryTimeoutMs: value.summaryTimeoutMs }),
    teardownTimeoutMs: value.teardownTimeoutMs,
    maxToolResultChars: value.maxToolResultChars })
}

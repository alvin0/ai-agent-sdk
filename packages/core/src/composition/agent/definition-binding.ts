import { bindCodeMode, captureAgentCodeMode, type ExperimentalCodeModeProvider } from "../../agent/tool/code-mode.ts"
import { defineAgent, type AgentDefinitionInput } from "../../agent/define/definition.ts"
import { ReasoningEffortId } from "../../primitives/brand.ts"
import { compositionOptions } from "../../internal/rust-host/composition-values.ts"
import { compositionPolicy } from "../../internal/rust-host/composition.ts"
import { objectValue, ownData } from "../common/data.ts"
import { captureModelTarget, resolveAgentModel } from "../provider/model-selection.ts"
import { captureToolDefinitions } from "../../agent/tool/capture.ts"
import { captureToolSources } from "../tool-source/definition.ts"
import { captureNativeTools, captureToolChoice } from "./native-tools.ts"
import { captureMemoryBinding } from "../memory/definition.ts"
import { captureRuntimeSkillSources } from "../skill-provider/definition.ts"
import { captureLifecycleHookOptions, captureRuntimeContextSections } from "./policy.ts"
import { assertAgentIdentitySnapshot } from "../identity/agent.ts"
import type { ProviderSelection } from "../provider/types.ts"
import type { RuntimeAgentBindingInput, RuntimeAgentDefinition, RuntimeAgentDefinitionInput } from "./types.ts"
import type { BoundRuntimeAgentDefinition } from "./definition.ts"
import { optionFields } from "./capture-options.ts"

interface Plan {
  failure?: string
  legacy: string[]
  bind: boolean
  effortError?: string
  defaultEffort: string
  identity: boolean
  sources: boolean
  native: boolean
}

function providerOptions(value: unknown) {
  if (value === undefined) return
  const source = objectValue(value)
  const headers = ownData(source, "headers", false)
  const body = ownData(source, "body", false)
  return compositionOptions("agentProviderOptions", { headers, body }, {
    headerValues: input => Object.values(objectValue(input)),
    copy: input => ({ ...objectValue(input) }),
  })
}

function captureWhenDefined<T>(value: unknown, capture: (input: unknown) => T) {
  return value === undefined ? undefined : capture(value)
}

function captureResources(raw: RuntimeAgentBindingInput, plan: Plan) {
  const tools = captureWhenDefined(raw.tools, captureToolDefinitions)
  const toolSources = plan.sources ? captureToolSources(raw.toolSources) : Object.freeze([])
  const nativeTools = plan.native ? captureNativeTools(raw.nativeTools) : Object.freeze([])
  const toolChoice = captureWhenDefined(raw.toolChoice, captureToolChoice)
  const memory = captureWhenDefined(raw.memory, captureMemoryBinding)
  const skills = captureWhenDefined(raw.skills, captureRuntimeSkillSources)
  const contextSections = captureWhenDefined(raw.contextSections, captureRuntimeContextSections)
  const provider = providerOptions(raw.providerOptions)
  if (plan.identity) assertAgentIdentitySnapshot({
    ...tools === undefined ? {} : { tools }, nativeTools, ...skills === undefined ? {} : { skills },
    ...raw.allowedSkillIds === undefined ? {} : { allowedSkillIds: raw.allowedSkillIds },
  })
  return { toolSources, memory, captured: { tools, skills, toolChoice, contextSections,
    nativeTools: nativeTools.length ? nativeTools : undefined,
    providerOptions: provider } }
}

function put(fields: Record<string, unknown>, key: string, value: unknown) {
  if (value !== undefined) fields[key] = value
}

export function bindRuntimeAgentDefinition(input: RuntimeAgentBindingInput, selection: ProviderSelection,
  provider?: ExperimentalCodeModeProvider, authoring = false): BoundRuntimeAgentDefinition {
  const { source, fields, references } = optionFields(input)
  const plan = compositionPolicy<Plan>("agentBind", { fields, context: authoring, provider: provider !== undefined })
  if (plan.failure) ownData(source, plan.failure, false)
  const raw = Object.fromEntries(references) as unknown as RuntimeAgentBindingInput
  const model = resolveAgentModel(selection, raw.model)
  if (plan.effortError) throw new TypeError(plan.effortError)
  const effort = raw.effort === undefined ? undefined : ReasoningEffortId(raw.effort)
  const { toolSources, memory, captured } = captureResources(raw, plan)
  const code = captureWhenDefined(raw.experimentalCodeMode, captureAgentCodeMode)
  const bound = plan.bind ? bindCodeMode(provider, code) : undefined
  const resources: Record<string, unknown> = { ...raw, ...captured }
  const settings: Record<string, unknown> = {}
  for (const key of plan.legacy) put(settings, key, resources[key])
  put(settings, "experimentalCodeMode", bound)
  put(settings, "skillIds", raw.allowedSkillIds)
  Object.assign(settings, { provider: model.provider, model: model.id, effort: effort ?? plan.defaultEffort })
  const legacy = defineAgent(Object.freeze(settings) as unknown as AgentDefinitionInput)
  const result: Record<string, unknown> = { model }
  put(result, "experimentalCodeMode", code)
  put(result, "effort", effort)
  put(result, "maxTokens", raw.maxTokens)
  Object.assign(result, { legacy, toolSources })
  put(result, "memory", memory)
  if (raw.lifecycleHooks !== undefined) put(result, "lifecycleHooks",
    captureLifecycleHookOptions(raw.lifecycleHooks).lifecycleHooks)
  return Object.freeze(result) as unknown as BoundRuntimeAgentDefinition
}

export function defineRuntimeAgentDefinition(input: RuntimeAgentDefinitionInput): RuntimeAgentDefinition {
  return compositionOptions("agentAuthor", input, {
    target: value => captureModelTarget(value, false),
    bind(value, receiver) {
      const defaultModel = value as RuntimeAgentDefinitionInput["model"]
      const provider = { id: "definition-author", displayName: "Definition author", family: "definition-author",
        routes: [defaultModel.provider], defaultModel }
      const selection = { providers: [provider] }
      return bindRuntimeAgentDefinition(receiver as RuntimeAgentBindingInput, selection, undefined, true)
    },
    lifecycleHooks: value => captureLifecycleHookOptions(value).lifecycleHooks,
  })
}

export function cloneRuntimeAgentDefinition(source: RuntimeAgentDefinition,
  overrides: Partial<Omit<RuntimeAgentDefinitionInput, "id">> & { readonly id: string }): RuntimeAgentDefinition {
  return compositionOptions("agentClone", { source, overrides }, {
    define: value => defineRuntimeAgentDefinition(value as RuntimeAgentDefinitionInput),
  })
}

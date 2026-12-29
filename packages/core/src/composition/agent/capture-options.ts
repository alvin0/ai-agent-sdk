import { captureSessionCodeMode } from "../../agent/tool/code-mode.ts"
import { captureGrantList } from "../../agent/tool/nested.ts"
import { captureOutputFormat } from "../../agent/define/output-format.ts"
import { captureToolDefinitions } from "../../agent/tool/capture.ts"
import { resolveImageRetention } from "../../agent/history/image-retention.ts"
import { resolveToolErrorRendering } from "../../agent/tool/errors.ts"
import { readDataFields } from "../../internal/rust-host/plain.ts"
import { compositionPolicy } from "../../internal/rust-host/composition.ts"
import { teamError, type TeamFault } from "../../internal/rust-host/run-team-error.ts"
import { resolveAgentModel } from "../provider/model-selection.ts"
import { captureToolSources } from "../tool-source/definition.ts"
import { captureMemoryBinding } from "../memory/definition.ts"
import { captureRuntimeSkillSources } from "../skill-provider/definition.ts"
import { objectValue, optionalAbortSignal, ownData } from "../common/data.ts"
import type { ProviderSelection } from "../provider/types.ts"
import { captureAdditionalInstructions } from "./instructions.ts"
import { captureApprovalBroker, captureInterceptors, captureLifecycleHookOptions, captureRuntimeContextSections,
  captureSpillStore, captureTurnHooks, captureUsagePolicy, captureUserInputBroker } from "./policy.ts"
import type { RuntimeAgentSessionOptions } from "./types.ts"
import type { CapturedInvocationOptions } from "./options.ts"

type Capture = (value: unknown) => unknown
interface Plan {
  actions: readonly [string, "copy" | "capture"][]
  failure?: string
  error?: TeamFault
}

function describe(value: unknown) {
  const kind = typeof value
  switch (kind) {
    case "undefined": return null
    case "number": return { kind, value: Number.isFinite(value) ? value : null }
    case "string": case "boolean": return { kind, value }
    default: return { kind }
  }
}

// Metadata is own data. Reading descriptors never runs a getter or calls an object's toJSON.
export function optionFields(value: unknown) {
  const source = value && typeof value === "object" && !Array.isArray(value) ? value : objectValue(value)
  const fields = Object.create(null) as Record<string, ReturnType<typeof describe> | { failed: true }>
  const references = new Map<string, unknown>()
  for (const key of Reflect.ownKeys(source)) {
    const descriptor = Object.getOwnPropertyDescriptor(source, key)
    const name = typeof key === "string" ? key : "\0"
    if (descriptor && !("value" in descriptor)) {
      fields[name] = { failed: true }
    } else {
      references.set(name, descriptor?.value)
      fields[name] = describe(descriptor?.value)
    }
  }
  return { source, fields, references }
}

function captureOptions(input: unknown, operation: string, capture: (key: string, value: unknown) => unknown,
  context?: boolean) {
  if (input === undefined || (input !== null && typeof input === "object" && readDataFields(input))) {
    return Object.freeze({})
  }
  const { source, fields, references } = optionFields(input)
  const { actions, error, failure } = compositionPolicy<Plan>(operation, { fields, context })
  const options: Record<string, unknown> = {}
  for (const [key, effect] of actions) {
    const value = references.get(key)
    const retained = effect === "copy" ? value : capture(key, value)
    if (retained !== undefined) options[key] = retained
  }
  if (failure !== undefined) ownData(source, failure, false)
  if (error) throw teamError(error)
  return Object.freeze(options)
}

function sessionResource(key: string, value: unknown) {
  switch (key) {
    case "tools": return captureToolDefinitions(value)
    case "toolSources": return captureToolSources(value)
    case "experimentalPrograms": return captureGrantList(value)
    case "experimentalCodeMode": return captureSessionCodeMode(value)
    case "memory": return captureMemoryBinding(value)
    case "skills": return captureRuntimeSkillSources(value)
    case "imageRetention": return (resolveImageRetention as Capture)(value)
    case "toolErrorRendering": return resolveToolErrorRendering(value)
    default: return sessionCallbacks(key, value)
  }
}

function sessionCallbacks(key: string, value: unknown) {
  switch (key) {
    case "approvals": return captureApprovalBroker(value)
    case "spillStore": return captureSpillStore(value)
    case "userInput": return captureUserInputBroker(value)
    case "interceptors": return captureInterceptors(value)
    case "contextSections": return captureRuntimeContextSections(value)
    case "hooks": return captureTurnHooks(value)
    case "usagePolicy": return captureUsagePolicy(value)
    case "lifecycleHooks": return captureLifecycleHookOptions(value).lifecycleHooks
    default: throw new TypeError("Unknown runtime option")
  }
}

// The parser runs with the original schema as its receiver. Keep the sequential schema validator's read barriers.
function structuredOutput(input: unknown) {
  let output: object, schema: object, parse: (value: unknown) => unknown
  let format: ReturnType<typeof captureOutputFormat>
  let captured: unknown
  compositionPolicy("agentStructuredOutput", null, effect => {
    switch (effect) {
      case "object": output = objectValue(input); break
      case "schema": schema = objectValue(ownData(output, "schema")); break
      case "parser":
        parse = ownData(schema, "parse") as typeof parse
        return typeof parse === "function"
      case "format":
        format = captureOutputFormat({ type: "json_schema", name: ownData(output, "name"),
          schema: ownData(schema, "jsonSchema") } as Parameters<typeof captureOutputFormat>[0])
        return format?.type === "json_schema"
      case "result":
        if (format?.type === "json_schema") {
          captured = Object.freeze({ name: format.name, schema: Object.freeze({
            jsonSchema: format.schema, parse: parse.bind(schema),
          }) })
        }
    }
    return null
  })
  return captured
}

export function captureRuntimeSessionOptions(input: unknown): RuntimeAgentSessionOptions {
  return captureOptions(input, "sessionOptions", sessionResource)
}

export function captureInvocationOptions(input: unknown, selection?: ProviderSelection): CapturedInvocationOptions {
  return captureOptions(input, "invocationOptions", (key, value) => {
    switch (key) {
      case "structuredOutput": return structuredOutput(value)
      case "model": return resolveAgentModel(selection!, value)
      case "signal": return optionalAbortSignal(value)
      case "additionalInstructions": return captureAdditionalInstructions(value)
      default: throw new TypeError("Unknown invocation option")
    }
  }, selection !== undefined)
}

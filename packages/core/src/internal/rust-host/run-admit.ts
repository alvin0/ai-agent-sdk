import { performMemoryStore } from "./run-memory-store-effect.ts"
import type { Action, Context, OpenRun, Reply } from "./run-effect-ports.ts"
import type { RunCapabilities, SkillDiscovery } from "./run-capabilities.ts"
import type { Completion, Effect } from "./run-protocol.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import { toolRegistrations } from "./run-registrations.ts"
import { skillEvents } from "./run-skill-events.ts"
import { admitLifecycle } from "./run-callbacks.ts"

type Listing = { discover: NonNullable<RunCapabilities["discoverSkills"]>; value?: SkillDiscovery }
type Run = OpenRun & { listed?: Listing; initialTools: readonly ToolDefinition[] }
type Delivery = { detached: boolean; list: boolean }
type Direct = Partial<RunCapabilities> | undefined
type Immediate = Action<"terminalRecovery" | "validateOutput" | "finalPrompt" | "finalConfirmed" | "renderToolError">
type Output = Extract<Completion, { kind: "outputValidated" }>

function validated(effect: Action<"validateOutput">, host: Direct): Output {
  const validate = host?.validateOutput
  if (validate === undefined) throw new Error("Missing output validator")
  const { id } = effect
  try {
    validate(JSON.parse(effect.text))
    return { kind: "outputValidated", id, valid: true }
  } catch { return { kind: "outputValidated", id, valid: false } }
}

function rendered(effect: Action<"renderToolError">, host: Direct): Completion {
  const render = host?.renderToolError
  if (render === undefined) throw new Error("Missing tool error renderer")
  const { id } = effect
  let text
  try { text = render(Object.freeze(effect.failure)) } catch { text = undefined }
  return { kind: "toolErrorRendered", id, text: typeof text === "string" ? text : undefined }
}

export function immediate(effect: Action<"validateOutput">, host: Direct): Output
export function immediate(effect: Immediate, host: Direct): Completion
export function immediate(effect: Immediate, host: Direct): Completion {
  const { id } = effect
  switch (effect.kind) {
    case "validateOutput": return validated(effect, host)
    case "renderToolError": return rendered(effect, host)
    case "terminalRecovery": {
      let value
      try { value = host?.hooks?.onTerminalRecovery?.(effect.context) } catch { value = null }
      return { kind: "terminalRecovered", id, formatted: typeof value === "string" ? value : null }
    }
    default: return finalize(effect, host)
  }
}

function finalize(effect: Action<"finalPrompt" | "finalConfirmed">, host: Direct): Completion {
  const caller = host?.finalize
  if (caller === undefined) throw new Error("Missing finalize callbacks")
  const { id } = effect
  if (effect.kind === "finalConfirmed") return { kind: "finalConfirmed", id, confirmed: caller.confirmed() === true }
  const { text, reason } = effect
  return { kind: "finalPrompted", id, message: caller.prompt({ text, reason } as Parameters<typeof caller.prompt>[0]) }
}

function lifecycle(run: Run, effect: Action<"lifecycleAdmission">, context?: Context) {
  const discover = run.direct?.discoverSkills
  const plan = toolPolicy<Delivery>("broker", {
    op: "admission", aborted: run.runSignal.aborted, cleanup: context?.step?.plan === "cleanup",
    prompt: effect.request.payload.kind === "userPromptSubmit", available: discover !== undefined,
    listed: run.listed !== undefined,
  })
  const signal = plan.detached ? new AbortController().signal : run.runSignal
  const listing = plan.list ? run.listed = { discover: discover! } : undefined
  return admitLifecycle(effect, run.direct, signal, context, run.failed, listing) as Reply
}

function snapshot(run: Run, id: number, skills: SkillDiscovery | undefined): Completion {
  const { direct } = run
  const captured = direct?.prepareToolSources?.(run.logContext?.logger)
  if (captured == null && skills === undefined) throw new Error("Missing tool-source snapshot capability")
  const value = captured ?? { tools: [], references: [], requestLimit: skills!.requestLimit }
  if (direct && skills !== undefined) direct.forcedSystem = skills.forcedSystem
  run.tools = run.initialTools.concat(value.tools)
  return { kind: "toolSourcesPrepared", id, snapshot: {
    tools: toolRegistrations(value.tools), references: value.references, requestLimit: value.requestLimit,
  } }
}

function sources(run: Run, id: number): Reply {
  const failed = (error: unknown) => ({ ...run.failed(id, error), skills: true })
  if (run.listed !== undefined) return snapshot(run, id, run.listed.value)
  let pending
  try { pending = run.direct?.discoverSkills?.() }
  catch (error) { return Promise.reject(error).catch(failed) }
  if (pending === undefined) return snapshot(run, id, undefined)
  return Promise.resolve(pending).then(value => {
    const events = skillEvents(run.direct, run.runSignal)
    return events ? events.then(() => snapshot(run, id, value), failed) : snapshot(run, id, value)
  }, failed)
}

function memory(run: OpenRun, effect: Action<"memoryStore">) {
  const store = run.direct?.memoryStore
  const logger = run.logContext?.logger
  if (store === undefined || logger === undefined) throw new Error("Missing memory store capability")
  return performMemoryStore(effect, store, run.runSignal, logger)
}

export function admit(run: OpenRun, effect: Effect, context?: Context): Reply {
  switch (effect.kind) {
    case "terminalRecovery":
    case "validateOutput":
    case "finalPrompt":
    case "finalConfirmed": return immediate(effect, run.direct)
    case "lifecycleAdmission": return lifecycle(run as Run, effect, context)
    case "memoryStore": return memory(run, effect)
    case "prepareToolSources": return sources(run as Run, effect.id)
    default: return run.issueOther(effect, context)
  }
}

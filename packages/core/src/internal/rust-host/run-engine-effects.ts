import { performWire, resumeHost } from "./host-executor.ts"
import type { Capability } from "./run-tool-handles.ts"
import type { RunCapabilities } from "./run-capabilities.ts"
import { effectSignal, hookReply, dispatchAbort, policyLifetime, catalogReceipt } from "./run-entry.ts"
import { defaultTeardownMs } from "./run-settlement.ts"
import { admitLifecycle, prepareSources, type HookContext } from "./run-callbacks.ts"
import { toolRegistrations } from "./run-registrations.ts"
import { performMemoryStore } from "./run-memory-store-effect.ts"
import { modelCapabilities } from "./run-effect-lifetime.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import { resolveProgramContexts } from "./run-program-contexts.ts"
import { applyEffects } from "./run-effect-driver.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { messageOf } from "../../errors/thrown-value.ts"
import type { HistorySnapshot } from "../../agent/history/history.ts"
import type { ToolCallContext } from "../../agent/tool/pipeline-contract.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { ToolError } from "../../agent/tool/errors.ts"
import { reviewEffects } from "./run-tool-after.ts"
import { estimatorPorts, type UsageEstimation, type UsageReceipt } from "./run-usage-estimator.ts"
import { attachProgram, type ProgramAttachment } from "./run-program-host.ts"
import { captured as immutableTools } from "../../agent/tool/callback-binding.ts"
import { programToolFacts } from "./run-program-capabilities.ts"
import { concurrency, prepare } from "./run-engine-tools.ts"
import type { captureCatalogCapabilities } from "./run-catalog-capabilities.ts"
import { workStamp } from "./run-work-clock.ts"
import { runPipelineTimer } from "./run-pipeline-timer.ts"
import { runStamp } from "./run-engine-model.ts"
import type { Effect, Completion, ToolReceipt, StartedReceipt } from "./run-protocol.ts"
import type { EffectLease } from "./run-leases.ts"
import { bindEffectPorts, type EffectOptions } from "./run-effect-ports.ts"
export { toolRegistrations, toolPolicyRegistrations } from "./run-registrations.ts"
export { runStamp } from "./run-engine-model.ts"
export type { Effect, Completion } from "./run-protocol.ts"
export type { HookContext } from "./run-callbacks.ts"

// A runtime source can replace the whole catalog. Only a static program
// catalog exposes its context callbacks at session entry.
export function sessionSources(slots: RunCapabilities, tools: readonly ToolDefinition[]) {
  const skills = slots.discoverSkills !== undefined
  const runtime = slots.prepareToolSources !== undefined
  const programs = slots.programHost !== undefined
  if (!skills && !runtime && !programs) return undefined
  return { skills, runtime, contexts: programs && !runtime && tools.some(tool => tool.experimentalProgramContext !== undefined) }
}

export function runEffects(
  registry: EffectLease["registry"], request: EffectLease["request"],
  initialTools: readonly ToolDefinition[], ...options: EffectOptions
) {
  const [, record, direct] = options
  const { signal } = request
  if (signal === undefined) throw new Error("Run effects require a cancellation signal")
  let tools = initialTools
  // One identity pin per run. The live catalog methods still supply every
  // request, including request-specific replacements and reordered tools.
  let facts: WeakMap<ToolDefinition, import("./run-program-capabilities.ts").ProgramFacts> | undefined
  let pin: { version: number; tools: readonly ToolDefinition[]; rows: ReturnType<typeof programToolFacts> } | undefined
  const ports = bindEffectPorts(registry, request, ...options)
  const { work, observer, model, callbacks, bindRunLogger, fault, resultWave, errors, leases, failed, host, publishDetached, batch } = ports
  const { started, programs, timers, retireTimer, inFlightTools, toolSignal, forget, capability, store,
    track, launchTool, launchTimedTool } = leases
  let abortedBeforeModelDispatch = false
  let catalogMode: ReturnType<typeof captureCatalogCapabilities>["mode"] | undefined
  function executeTool(
    effect: Extract<Effect, { kind: "execute" | "executeTool" }>,
  ): Completion | Promise<Completion> {
    const definition = effect.kind === "executeTool" ? tools[effect.tool] : tools.find(tool => tool.name === effect.call.toolName)
    const prepared = prepare(effect.call, definition)
    const launch = () => launchTool(prepared, effect.turn, effect.step, toolSignal())
    const task = work === undefined || effect.kind !== "executeTool" || "error" in prepared
      ? launch() : work.measure(effect.slot, prepared.tool.awaitsPerson ? "person" : "tool", launch)
    return resumeHost(task, (receipt: ToolReceipt): Completion => receipt.kind === "result"
      ? { kind: "tool", id: effect.id, result: receipt.result }
      : { kind: "failure", id: effect.id, error: receipt.error, diagnostic: receipt.diagnostic, callId: effect.call.callId })
  }
  function launchPipeline(
    slot: number, start: (scoped: AbortSignal) => StartedReceipt | Promise<StartedReceipt>,
  ): StartedReceipt | Promise<StartedReceipt> {
    const timer = timers.get(slot)
    if (timer === undefined) return start(toolSignal())
    const pending = timer.read(start)
    const complete = (reply: Awaited<typeof pending>): StartedReceipt => {
      if (reply.kind === "settled") return reply.value
      retireTimer(slot)
      forget(slot)
      return { kind: "pipelineTimedOut" }
    }
    if (!(pending instanceof Promise)) return complete(pending)
    return track(pending.then(complete, fault))
  }
  function connectProgram(
    effect: { slot: number; step: number; turn: number }, attachment: Parameters<typeof attachProgram>[1],
    tool: Capability["tool"], snapshot?: HistorySnapshot,
  ) {
    const { slot } = effect
    if (direct?.programHost === undefined || programs === undefined) throw new Error("Missing program capability")
    const close = attachProgram(direct.programHost, attachment, tool.call, {
      lifecycle: direct.lifecycle, notifyResult: resultWave,
      tools, position: { ...callbacks(), turn: effect.turn, step: effect.step }, signal: toolSignal(),
      teardownMs: direct.toolTeardownMs ?? defaultTeardownMs, policies: direct.policies ?? [],
      broker: direct.approvals, errors, retained: programs.retained,
      wait(waiting) {
        if (!programs.closes.has(slot)) return
        timers.get(slot)?.wait(waiting)
        programs.deadlines.get(slot)?.(waiting)
        if (!tool.tool.awaitsPerson) work?.change(slot, waiting ? "person" : "tool")
      },
      publication: observer === undefined && direct.publishEvents !== true ? undefined : {
        stamp: runStamp,
        observation: observer,
        notifyStream: direct.notifyProgramStream,
      },
      async checkpoint(call, signal) {
        const callback = direct.hooks?.checkpoint
        if (callback === undefined || snapshot === undefined) return undefined
        try {
          await callback.call(direct.hooks, {
            kind: "before-tool-dispatch", call: deepFreeze(call), snapshot: deepFreeze(snapshot),
            parentCallId: tool.call.callId, signal,
          })
          return undefined
        } catch (error) {
          return messageOf(error)
        }
      },
    })
    programs.closes.set(slot, close)
  }
  const perform = (effect: Effect, context?: HookContext): Completion | Promise<Completion> => {
    try {
      if (ports.activePolicy && policyLifetime(effect.kind) === "close") ports.closePolicy()
      switch (effect.kind) {
        case "resolveProgramContexts":
          return { kind: "programContextsResolved", id: effect.id, replies: resolveProgramContexts(effect.requests, tools) }
        case "resolveContext": return effectReceipt("resolveSection", effect.request, direct?.contextScope, signal, deepFreeze, direct?.contextSections?.[effect.request.section], performWire, effect.id)
        case "terminalRecovery":
        case "validateOutput": return effectReceipt<Completion>("callback", effect, direct)
        case "prepareTool": {
          // Generated controls live in the managed catalog. Only resolve a
          // capability when the scheduler needs the host policy pipeline.
          const registered = tools[effect.tool]
          const definition = registered?.name === effect.call.toolName
            ? registered : direct?.managedControl?.(effect.call.toolName)
          const { slot, turn, step } = effect
          retireTimer(slot)
          if (effect.pipeline !== undefined && definition !== undefined) {
            timers.set(slot, runPipelineTimer(effect.pipeline.milliseconds, toolSignal(), definition.name, direct?.toolTeardownMs ?? defaultTeardownMs))
          }
          const tool = prepare(effect.call, definition)
          if ("error" in tool) {
            return { kind: "toolPrepared", id: effect.id, preparation: { kind: "failed", error: tool.error } }
          }
          forget(slot)
          const context: ToolCallContext = {
            ...callbacks(), ...effect.call, turn, step, signal: timers.get(slot)?.signal ?? toolSignal(), tool: tool.tool, args: tool.args,
          }
          const rewrite = direct?.policies?.some(policy => policy.rewritesArguments?.(context) ?? (policy.permission !== undefined))
          const mode = rewrite ? false : catalogMode?.(tool.tool, tool.args) ?? concurrency(tool.tool, tool.args)
          if (effect.exclusiveProgram && (mode === false || mode === "exclusive")) {
            const binding = direct?.programHost?.binding
            if (!binding?.openExclusiveProgram) throw new Error("Missing program capability")
            const port = JSON.parse(binding.openExclusiveProgram(effect.id)) as ProgramAttachment
            if (port.kind === "rejected") {
              const { code, message } = port
              started.set(slot, { kind: "result", result: { admitted: false, error: { code, message } } })
            } else {
              connectProgram(effect, port, tool)
              started.set(slot, launchTool(tool, turn, step, context.signal))
            }
            return batch().settle({ kind: "settleTools", id: effect.id, slots: [slot] })
          }
          const args = store({ tool, context, slot })
          return { kind: "toolPrepared", id: effect.id, preparation: { kind: "ready", args, mode } }
        }
        case "toolPolicy": {
          const port = ports.openPolicy(effect.slot)
          return batch().wave(effect, () => port.perform(effect.actions),
            receipts => ({ kind: "toolPolicy", id: effect.id, receipts }), port.close)
        }
        case "toolAfter": {
          const { context, startedAt, metadata } = capability(effect.args)
          forget(effect.slot)
          const result = metadata === undefined ? effect.result : { ...effect.result, meta: metadata }
          return batch().wave(effect, () =>
            reviewEffects(effect.policies, result, context, direct?.policies ?? [], errors, effect.hook, resultWave, startedAt),
            reply => ({ kind: "toolAfter", id: effect.id, ...reply }))
        }
        case "toolPolicyAbort":
          throw ToolError.fatal(effect.message, effect.code)
        case "startTool": {
          const entry = capability(effect.args)
          const { tool, slot, checkpoint } = entry
          if (slot !== effect.slot || started.has(slot)) throw new Error("Invalid tool capability")
          if (effect.retain !== undefined) entry.retain = true
          if (effect.retain) entry.startedAt = performance.now()
          const attach = (program?: Extract<ProgramAttachment, { kind: "open" }>) => {
            if (program) connectProgram(effect, program, tool, checkpoint ?? context?.snapshot)
          }
          const result = performWire<StartedReceipt | Promise<StartedReceipt> | undefined>(effect.action, {
            around(program?: Extract<ProgramAttachment, { kind: "open" }>) {
              attach(program)
              ports.startAround(effect, effect.around!)
            },
            launch(program?: Extract<ProgramAttachment, { kind: "open" }>) {
              attach(program)
              if (!entry.retain) forget(slot)
              const tracking = timers.has(slot) ? new Set<Promise<StartedReceipt>>() : inFlightTools
              const launch = () => launchPipeline(slot, scoped => effect.deadline === undefined
                ? launchTool(tool, effect.turn, effect.step, scoped, tracking)
                : launchTimedTool(slot, tool, effect.turn, effect.step, effect.deadline, scoped, tracking))
              return work === undefined ? launch() : work.measure(slot, tool.tool.awaitsPerson ? "person" : "tool", launch)
            },
          })
          if (result !== undefined) started.set(slot, result)
          return effect.settle === undefined || signal.aborted
            ? { kind: "toolStarted", id: effect.id }
            : batch().settle({ kind: "settleTools", id: effect.id, slots: effect.settle })
        }
        case "lifecycleAdmission": return admitLifecycle(effect, direct, signal, context, failed)
        case "memoryStore": {
          const store = direct?.memoryStore
          const logger = callbacks()?.logger
          if (store === undefined || logger === undefined) throw new Error("Missing memory store capability")
          return performMemoryStore(effect, store, signal, logger)
        }
        case "captureModelCatalog": {
          // Each capture observes the original getters and advances the host generation.
          for (let paired = false;; paired = true) {
            const captured = direct?.captureRequestCatalog?.(signal)
            if (captured === undefined) throw new Error("Missing request catalog capability")
            const question = direct?.programHost?.question
            tools = question === undefined ? captured.tools : [...captured.tools, question]
            catalogMode = captured.mode
            if (captured.allSchemas.length === 0) delete request.tools
            else request.tools = captured.allSchemas
            const host = direct?.programHost
            const prior = pin !== undefined && pin.tools.length === tools.length &&
              tools.every((tool, i) => pin!.tools[i] === tool) ? pin : undefined
            const programFacts = prior?.rows ?? (host && programToolFacts(tools, host.generation, facts ??= new WeakMap()))
            switch (catalogReceipt(!paired && effect.contextOnly, effect.pairIfEmpty, programFacts)) {
              case "pair": continue
              case "empty": return { kind: "modelCatalogCaptured", id: effect.id, snapshot: { tools: [], programFacts: [] } }
              case "render": return { kind: "modelCatalogCaptured", id: effect.id, snapshot: { tools: [], programFacts: programFacts! } }
              case "model": {
                pin = programFacts && question === undefined && tools.every(tool => immutableTools.has(tool))
                  ? { version: effect.id, tools: tools.slice(), rows: programFacts } : undefined
                return { kind: "modelCatalogCaptured", id: effect.id, snapshot: {
                  ...(paired ? { paired } : {}), requestLimit: captured.requestLimit,
                  ...(captured.programRequestWidth === undefined ? {} : { programRequestWidth: captured.programRequestWidth }),
                  ...(prior ? { tools: [], catalogRef: {
                    version: prior.version, generations: prior.rows.map(row => row.generation),
                  } } : { tools: toolRegistrations(captured.tools, true), ...(programFacts && { programFacts }) }),
                } }
              }
            }
          }
        }
        case "prepareToolSources":
          return prepareSources(effect, direct, initialTools, value => { tools = value }, () => callbacks()?.logger, failed)
        case "executeTool":
        case "execute":
          return executeTool(effect)
        case "settleTools":
          return batch().settle(effect)
        case "continueAround": {
          const { around } = ports
          if (around === undefined) throw new Error("Missing around-tool capability")
          return resumeHost(around.port.perform(effect.actions), (rows): Completion => {
            for (const { slot, receipt } of rows) {
              if (receipt.kind === "pipelineExpired") {
                retireTimer(slot)
                forget(slot)
              }
            }
            return { kind: "aroundReceived", id: effect.id, receipts: rows }
          })
        }
        default:
          return host.perform(effect, context)
      }
    } catch (error) {
      return failed(effect.id, error)
    }
  }
  return {
    errors, reports: model.reports, perform, signal, observer, bindRunLogger, publishDetached,
    modelHost: modelCapabilities(direct, record !== undefined),
    stamp: () => work?.sample() ?? workStamp(false),
    beginObservationScope: model.beginObservationScope,
    takeObservationReceipt: model.takeObservationReceipt,
    estimateUsage(input: UsageEstimation) {
      return effectReceipt<UsageReceipt | Promise<UsageReceipt>>("startEstimate", direct, model, input, signal, estimatorPorts)
    },
    resume<T>(
      effects: readonly Effect[], apply: (completions: Completion[] | undefined) => T | Promise<T>, context?: HookContext,
    ): T | Promise<T> {
      const [first] = effects
      const route = effectSignal(context?.step?.plan, first, signal)
      if (route === "commit") {
        // Even after cancellation, a dispatched CAS may already have committed.
        // The typed receipt, rather than the generic abort path, closes the operation.
        return resumeHost(perform(first!, context), reply => apply([reply]))
      }
      const activeSignal = route === "shield" ? new AbortController().signal : signal
      if (context?.hookTiming !== undefined) {
        const [effect] = effects
        if (effect === undefined || effects.length !== 1 || effect.id !== context.hookTiming.id) throw new Error("Invalid hook timer effect")
        if (activeSignal.aborted) return apply(undefined)
        return Promise.resolve(perform(effect, context)).then(reply =>
          apply(hookReply(activeSignal.aborted, reply) === "discard" ? undefined : [reply]))
      }
      return applyEffects(activeSignal, effects, perform, apply, context)
    },
    takeBackground() { return direct?.lifecycle?.drain() },
    projectProgramTools(slots: readonly number[]) {
      const all = new Set(tools.map(tool => tool.name))
      const visible = new Set(slots.map(slot => tools[slot]?.name))
      const filtered = request.tools?.filter(schema => !all.has(schema.name) || visible.has(schema.name))
      if (filtered === undefined || filtered.length === 0) delete request.tools
      else request.tools = filtered
    },
    retireToolTimers(slots?: readonly number[]) {
      if (slots !== undefined) for (const slot of slots) { retireTimer(slot); forget(slot) }
    },
    markModelDispatchAbort(effects: readonly Effect[]) {
      abortedBeforeModelDispatch = dispatchAbort(ports.enteredBeforeStep, signal, model, effects) === "mark"
      return abortedBeforeModelDispatch
    },
    get abortedBeforeModelDispatch() { return abortedBeforeModelDispatch },
    get modelReport() { return model.report },
    get accountingStop() { return model.accountingStop },
    get modelTiming() { return model.timing },
    interruptedModel: (stamp: ReturnType<typeof runStamp>) => model.interrupted(stamp, direct?.modelTeardownMs ?? defaultTeardownMs),
    close: ports.close,
  }
}

import { toolFlow } from "./tool-host-contract.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import type { SdkLogger } from "../../logging/types.ts"
import type { ToolCallContext } from "../../agent/tool/pipeline-contract.ts"
import type { HistorySnapshot } from "../../agent/history/history.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import type { Effect, ToolReceipt, StartedReceipt } from "./run-protocol.ts"
import { execute, prepare, type PreparedTool, type ToolReply, type toolFaultSink } from "./run-engine-tools.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { runToolDeadline, type ToolDeadline } from "./run-tool-deadline.ts"
import type { runPipelineTimer } from "./run-pipeline-timer.ts"
import { effectReceipt } from "./run-effect-binding.ts"

type RunningTool = ToolReceipt | Promise<ToolReceipt>

export type Capability = {
  retain?: true
  startedAt?: number
  metadata?: ToolReply["meta"]
  tool: Exclude<PreparedTool, { error: unknown }>; context: ToolCallContext; slot: number; checkpoint?: HistorySnapshot
}

export function toolHandles(
  signal: AbortSignal, hasPrograms: boolean, fault: ReturnType<typeof toolFaultSink>,
  callbacks: () => { runId: string; conversationId: string; logger?: SdkLogger } | undefined,
  teardown: () => number,
) {
  const prepared = new Map<number, Capability>()
  type ArgumentLeases = {
    acquire(slot: number): number
    current(slot: number): number | null | undefined
    retire(slot: number, ticket?: number): readonly number[] | Uint32Array
    free?(): void
  }
  let argumentsBook: ArgumentLeases | undefined
  const started = new Map<number, StartedReceipt | Promise<StartedReceipt>>()
  const programs = !hasPrograms ? undefined : {
    retained: new Map<string, string>(),
    closes: new Map<number, (reason: unknown) => void>(),
    deadlines: new Map<number, (waiting: boolean) => void>(),
  }
  const timers = new Map<number, ReturnType<typeof runPipelineTimer>>()
  function retireTimer(slot: number) {
    const timer = timers.get(slot)
    if (timers.delete(slot)) timer!.dispose()
  }
  const inFlightTools = new Set<Promise<StartedReceipt>>()
  let toolScope: ({ controller: AbortController } & ReturnType<typeof runAbortScope>) | undefined
  const toolSignal = () => {
    if (toolScope === undefined) {
      const controller = new AbortController()
      toolScope = { controller, ...runAbortScope(controller, signal) }
    }
    return toolScope.signal
  }
  function forget(slot: number, head?: number): void {
    if (argumentsBook) for (const id of argumentsBook.retire(slot, head)) prepared.delete(id)
  }
  const lease = { prepared, missing: (live: boolean) => effectReceipt<Capability>("missingArgument", live) }
  function capability(id: number, source = prepared): Capability {
    return toolFlow("capability", source.get(id), source, lease)
  }
  function store(value: Capability): number {
    if (!argumentsBook) {
      const runtime = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & { RunArgumentLeases: new () => ArgumentLeases }
      argumentsBook = new runtime.RunArgumentLeases()
    }
    const next = argumentsBook.acquire(value.slot)
    prepared.set(next, value)
    return next
  }
  function track<T extends StartedReceipt>(task: Promise<T>, pending = inFlightTools): Promise<T> {
    pending.add(task)
    void task.then(() => { pending.delete(task) })
    return task
  }
  function launchTool(
    tool: PreparedTool, turn: number, step: number, executionSignal: AbortSignal, tracking = inFlightTools,
  ): RunningTool {
    let task: ToolReply | Promise<ToolReply>
    try { task = execute(tool, turn, step, executionSignal, undefined, callbacks()) }
    catch (error) { return fault(error) }
    const completed = (result: ToolReply): ToolReceipt => ({ kind: "result", result })
    if (!(task instanceof Promise)) return completed(task)
    return track(task.then(completed, fault), tracking)
  }
  function launchTimedTool(
    slot: number, tool: Exclude<PreparedTool, { error: unknown }>, turn: number, step: number, deadline: ToolDeadline,
    executionSignal = toolSignal(), tracking = inFlightTools,
  ) {
    try {
      const pending = runToolDeadline(executionSignal, deadline, tool.tool.name, teardown(),
        (signal, expiry, wait) => {
          toolFlow("link", programs, slot, wait)
          return execute(tool, turn, step, signal, expiry, callbacks())
        })
      if (!(pending instanceof Promise)) return pending
      return track(pending.catch(fault), tracking)
    } catch (cause) {
      return fault(cause)
    }
  }
  return {
    started, programs, timers, retireTimer, inFlightTools, toolSignal, forget, capability, store,
    track, launchTool, launchTimedTool,
    launchPacket(effect: Extract<Effect, { kind: "executeTool" }>, definition: ToolDefinition | undefined) {
      return launchTool(prepare(effect.call, definition), effect.turn, effect.step, toolSignal())
    },
    current: (slot: number) => argumentsBook?.current(slot),
    scope: (): ({ controller: AbortController } & ReturnType<typeof runAbortScope>) | undefined => toolScope,
    release() {
      prepared.clear()
      argumentsBook?.free?.()
      argumentsBook = undefined
    },
  }
}

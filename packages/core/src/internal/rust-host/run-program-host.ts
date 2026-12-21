import { captured } from "../../agent/tool/callback-binding.ts"
import { toolFlow, toolContract } from "./tool-host-contract.ts"
export { programGenerations } from "./program-handles.ts"
import { attachNestedToolPort, type NestedToolDescriptor } from "../../agent/tool/nested.ts"
import { createApprovalRequest, type ApprovalBroker } from "../../agent/tool/approval.ts"
import type { ToolCallContext, ToolCallRequest, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"
import type { ToolDefinition, ToolRunContext } from "../../agent/tool/definition.ts"
import type { AdmissionCallbacks } from "./run-lifecycle-admission.ts"
import { reviewEffects, type NotifyResult } from "./run-tool-after.ts"
import { aroundOutcome, toolFaultSink, concurrency, execute, prepare } from "./run-engine-tools.ts"
import { runToolAround } from "./run-tool-around.ts"
import { runToolDeadline, type ToolDeadline } from "./run-tool-deadline.ts"
import { toolPolicyPort, type ToolCapabilities } from "./run-tool-policy.ts"
import { runProgramPort, type Program, type ProgramBinding, type ProgramPublication, type ToolOutcome } from "./run-program-port.ts"

type Position = Pick<ToolRunContext, "turn" | "step" | "runId" | "conversationId" | "logger">
type Capability = { tool: Exclude<Parameters<typeof execute>[0], { error: unknown }>; context: ToolCallContext }

export type ProgramAttachment =
  | { kind: "open"; id: Program; descriptors: NestedToolDescriptor[] }
  | { kind: "rejected"; code: string; message: string }

export interface ProgramsHost {
  binding: ProgramBinding
  question?: ToolDefinition | undefined
  generation(tool: ToolDefinition): number
  source(name: string): ToolDefinition | undefined
  plainSource?(name: string): ToolDefinition | undefined
}

/** Keep child values and user callback capabilities local to this execution scope. */
export function attachProgram(
  host: ProgramsHost,
  attachment: Extract<ProgramAttachment, { kind: "open" }>,
  parent: ToolCallRequest,
  input: {
    tools: readonly ToolDefinition[]; position: Position; signal: AbortSignal; teardownMs: number;
    lifecycle?: AdmissionCallbacks | undefined; notifyResult: NotifyResult;
    wait(waiting: boolean): void;
    policies: readonly ToolInterceptor[]; broker?: ApprovalBroker | undefined; errors: unknown[];
    retained: Map<string, string>; publication?: ProgramPublication | undefined;
    checkpoint(call: ToolCallRequest, signal: AbortSignal): string | undefined | Promise<string | undefined>;
  },
) {
  const { tools, position, policies, broker, errors } = input
  const fault = toolFaultSink(errors)
  const state = {
    tools, host, parent, position, captured, prepare, concurrency, broker, createApprovalRequest, fault, aroundOutcome,
    deadline(tool: Capability["tool"], deadline: ToolDeadline) {
      return runToolDeadline(children(), deadline, tool.tool.name, input.teardownMs,
        (signal, expired) => execute(tool, position.turn, position.step, signal, expired, position, "caller"))
    },
    run: (tool: Capability["tool"]) => execute(tool, position.turn, position.step, children(), undefined, position, "caller"),
    byName: new Map(tools.map((tool, index) => [tool.name, index])),
    slots: new Map<number, Capability>(), next: 0,
    get execution() { return execution },
    notify: undefined as ((waiting: boolean) => void) | undefined,
  }
  const context = (id: number) => toolFlow<ToolCallContext>("authorityContext", state, id)
  // Child execution lives until the program closes, including after each
  // successful body returns. The parent signal carries its own timeout.
  const shutdown = new AbortController()
  let execution: AbortSignal
  const children = () => typeof AbortSignal.any === "function"
    ? AbortSignal.any([execution, shutdown.signal]) : shutdown.signal
  const cancel = () => shutdown.abort(execution.reason)
  function follow(signal: AbortSignal) {
    execution?.removeEventListener("abort", cancel)
    execution = signal
    if (typeof AbortSignal.any !== "function") {
      if (signal.aborted) cancel()
      else signal.addEventListener("abort", cancel, { once: true })
    }
  }
  follow(input.signal)

  let policy: ReturnType<typeof toolPolicyPort> | undefined
  const openPolicy = () => policy ??= toolPolicyPort(policies, toolFlow<ToolCapabilities>("authorityPolicy", state, {
    lifecycle: undefined, context,
    replace: (id, value) => toolFlow<number>("authorityReplace", state, id, value),
    error: cause => errors.push(cause) - 1, getError: id => errors[id], approve: undefined,
  } satisfies ToolCapabilities, input.lifecycle))

  function executeChild(id: number, deadline: ToolDeadline | undefined): ToolOutcome | Promise<ToolOutcome> {
    return toolFlow("authorityExecute", state, id, deadline)
  }

  let around: ReturnType<typeof runToolAround> | undefined
  function closeAround(reason: unknown) {
    around?.close(reason)
    around = undefined
  }
  const port = runProgramPort(host.binding, attachment, {
    wait: input.wait,
    observe(notify) { state.notify = notify },
    plainArguments: (name, index) => toolFlow("authorityPlain", state, name, index),
    executePlain(index, call, timeout) {
      return toolFlow("authorityPlainBody", state, index, { call, timeout })
    },
    prepare: (index, call) => toolFlow("authorityPrepare", state, index, call),
    authorize: actions => openPolicy().perform(actions),
    checkpoint: (_args, call) => input.checkpoint(call, execution),
    execute: executeChild,
    around(actions, deadline) {
      around ??= runToolAround(policies, {
        context,
        execute: id => toolFlow("authorityAround", state, id, deadline),
        fault: cause => fault(cause),
        getError: id => errors[id],
      })
      return around.perform(actions)
    },
    releaseAround: () => closeAround(new Error(toolContract().nestedClosed)),
    review: (args, callbacks, result, hook) => reviewEffects(callbacks, result, context(args), policies, errors, hook, input.notifyResult),
    sourceGeneration: name => toolFlow("authoritySource", state, name), error: id => errors[id], rememberError: cause => errors.push(cause) - 1,
    retained: input.retained,
  }, input.publication)
  attachNestedToolPort(parent, port, follow)
  return (reason: unknown) => {
    execution.removeEventListener("abort", cancel)
    shutdown.abort(new Error(toolContract().programClosed))
    closeAround(reason)
    policy?.close(reason)
    state.slots.clear()
  }
}

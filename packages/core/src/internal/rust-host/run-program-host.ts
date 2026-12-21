import { requiredProgramValue, requiredProgramTool, programArgumentId } from "./program-authority.ts"
import { replacementValue, waitObserver, programAuthority, nestedClosed, programClosed } from "./program-handles.ts"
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
import { toolPolicyPort } from "./run-tool-policy.ts"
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
  const { sourceGeneration, plainArguments } = programAuthority(host, tools)
  const capabilities = new Map<number, Capability>()
  let next = 0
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

  function get(id: number) {
    return requiredProgramValue(capabilities.get(id))
  }
  function store(value: Capability) {
    const id = programArgumentId(next++)
    capabilities.set(id, value)
    return id
  }
  let policy: ReturnType<typeof toolPolicyPort> | undefined
  const openPolicy = () => policy ??= toolPolicyPort(policies, {
    lifecycle: input.lifecycle === undefined ? undefined : {
      registration: input.lifecycle, conversationId: position.conversationId,
      ...(position.runId === undefined ? {} : { runId: position.runId }),
    },
    context: id => get(id).context,
    replace(id, value) {
      const { tool, context } = get(id)
      const args = replacementValue(tool.tool, value)
      return store({ tool: { ...tool, args }, context: { ...context, args } })
    },
    error: cause => errors.push(cause) - 1,
    getError: id => errors[id],
    approve: broker === undefined ? undefined : (call, reason) => {
      const request = createApprovalRequest({
        callId: call.callId, toolName: call.toolName, args: call.args,
        turn: position.turn, step: position.step,
        ...(position.runId === undefined ? {} : { runId: position.runId }),
        ...(position.conversationId === undefined ? {} : { conversationId: position.conversationId }),
        ...(reason === undefined ? {} : { reason }),
      })
      return { request, pending: broker.request(request, call.signal) }
    },
  })

  const fault = toolFaultSink(errors)

  let notifyWait: ((waiting: boolean) => void) | undefined
  function executeChild(args: number, deadline: ToolDeadline | undefined): ToolOutcome | Promise<ToolOutcome> {
    const { tool } = get(args)
    const notify = waitObserver(tool.tool, notifyWait)
    notify?.(true)
    let value: ToolOutcome | Promise<ToolOutcome>
    try {
      value = executeBody(tool, deadline)
    } catch (error) {
      notify?.(false)
      throw error
    }
    if (value instanceof Promise) return notify ? value.finally(() => notify(false)) : value
    notify?.(false)
    return value
  }

  function executeBody(tool: Capability["tool"], deadline: ToolDeadline | undefined): ToolOutcome | Promise<ToolOutcome> {
    try {
      if (deadline !== undefined) {
        const result = runToolDeadline(children(), deadline, tool.tool.name, input.teardownMs,
          (signal, expired) => execute(tool, position.turn, position.step, signal, expired, position, "caller"))
        return result instanceof Promise ? result.catch(fault) : result
      }
      const result = execute(tool, position.turn, position.step, children(), undefined, position, "caller")
      return result instanceof Promise
        ? result.then(value => ({ kind: "result", result: value }), fault)
        : { kind: "result", result }
    } catch (cause) {
      return fault(cause)
    }
  }

  let around: ReturnType<typeof runToolAround> | undefined
  function closeAround(reason: unknown) {
    around?.close(reason)
    around = undefined
  }
  const port = runProgramPort(host.binding, attachment, {
    wait: input.wait,
    observe(notify) { notifyWait = notify },
    plainArguments,
    executePlain(index, call, timeout) {
      const tool = requiredProgramTool(tools[index])
      return executeBody({ tool, call, args: call.args }, timeout)
    },
    prepare(index, call) {
      const tool = prepare(call, tools[index])
      if ("error" in tool) return { kind: "failed", error: tool.error }
      const args = store({ tool, context: {
        ...position, ...call, parentCallId: parent.callId, signal: execution, tool: tool.tool, args: tool.args,
      } })
      return { kind: "ready", args, mode: concurrency(tool.tool, tool.args) }
    },
    authorize: actions => openPolicy().perform(actions),
    checkpoint: (_args, call) => input.checkpoint(call, execution),
    execute: executeChild,
    around(actions, deadline) {
      around ??= runToolAround(policies, {
        context: id => get(id).context,
        execute(id) {
          const pending = executeChild(id, deadline)
          return pending instanceof Promise ? pending.then(aroundOutcome) : aroundOutcome(pending)
        },
        fault: cause => fault(cause),
        getError: id => errors[id],
      })
      return around.perform(actions)
    },
    releaseAround: () => closeAround(nestedClosed()),
    review: (args, callbacks, result, hook) => reviewEffects(callbacks, result, get(args).context, policies, errors, hook, input.notifyResult),
    sourceGeneration, error: id => errors[id], rememberError: cause => errors.push(cause) - 1,
    retained: input.retained,
  }, input.publication)
  attachNestedToolPort(parent, port, follow)
  return (reason: unknown) => {
    execution.removeEventListener("abort", cancel)
    shutdown.abort(programClosed())
    closeAround(reason)
    policy?.close(reason)
    capabilities.clear()
  }
}

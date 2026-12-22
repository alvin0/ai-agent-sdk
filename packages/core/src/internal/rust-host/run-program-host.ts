import { captured } from "../../agent/tool/callback-binding.ts"
import { toolFlow } from "./tool-host-contract.ts"
export { programGenerations } from "./program-handles.ts"
import { attachNestedToolPort, type NestedToolDescriptor } from "../../agent/tool/nested.ts"
import { createApprovalRequest, type ApprovalBroker } from "../../agent/tool/approval.ts"
import type { ToolCallRequest, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"
import type { ToolDefinition, ToolRunContext } from "../../agent/tool/definition.ts"
import type { AdmissionCallbacks } from "./run-lifecycle-admission.ts"
import { reviewEffects, type NotifyResult } from "./run-tool-after.ts"
import { aroundOutcome, toolFaultSink, concurrency, execute, prepare } from "./run-engine-tools.ts"
import { runToolAround } from "./run-tool-around.ts"
import { runToolDeadline } from "./run-tool-deadline.ts"
import { toolPolicyPort } from "./run-tool-policy.ts"
import { runProgramPort, type Program, type ProgramBinding, type ProgramPublication } from "./run-program-port.ts"

type Position = Pick<ToolRunContext, "turn" | "step" | "runId" | "conversationId" | "logger">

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
  return toolFlow<(reason: unknown) => void>("attach", {
    host, parent, captured, prepare, concurrency, createApprovalRequest, toolFaultSink, aroundOutcome,
    execute, runToolDeadline, toolPolicyPort, runToolAround, reviewEffects, runProgramPort, attachNestedToolPort,
    index: (tools: readonly ToolDefinition[]) => new Map(tools.map((tool, index) => [tool.name, index])),
  }, attachment, input)
}

import { answerQuestion } from "./run-user-input-effect.ts"
import { captured } from "../../agent/tool/callback-binding.ts"
export { programGenerations } from "./program-handles.ts"
import { attachNestedToolPort, type NestedToolDescriptor } from "../../agent/tool/nested.ts"
import { createApprovalRequest } from "../../agent/tool/approval.ts"
import type { ToolCallRequest } from "../../agent/tool/pipeline-contract.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { reviewEffects } from "./run-tool-after.ts"
import { prepareCall, timeBody } from "./run-tool-handles.ts"
import { toolFaultSink, nestedHost } from "./run-engine-tools.ts"
import { runAround } from "./run-tool-around.ts"
import { runToolDeadline } from "./run-tool-deadline.ts"
import { toolPolicyPort } from "./run-tool-policy.ts"
import { settlesWithin } from "./run-host-wait.ts"
import { stageTeardown } from "./run-settlement.ts"
import { runProgramPort, type Program, type ProgramBinding } from "./run-program-port.ts"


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

/** JS references for a single attachment, retained by the child callbacks. */
export function programState(host: ProgramsHost, parent: ToolCallRequest) {
  return {
    host, parent, captured, prepareCall, createApprovalRequest, toolFaultSink, answerQuestion,
    executionHost: nestedHost, runToolDeadline, toolPolicyPort, runAround,
    reviewEffects, timeBody, runProgramPort, attachNestedToolPort, settlesWithin, stageTeardown,
    index: (tools: readonly ToolDefinition[]) => new Map(tools.map((tool, index) => [tool.name, index])),
  }
}

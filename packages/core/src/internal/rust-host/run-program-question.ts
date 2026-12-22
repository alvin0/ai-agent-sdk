import type { UserInputBroker } from "../../agent/mode/user-input.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { markValidatedControl } from "../../agent/tool/generated-control.ts"
import { toolFlow } from "./tool-host-contract.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { clarificationSchema } from "./run-engine-schema.ts"
import { runUserInputEffect } from "./run-user-input-effect.ts"

/** The generated capability only forwards the validated request to the broker. */
export function programQuestion(
  interactive: boolean, broker: UserInputBroker | undefined, timeoutMs: number | undefined,
): ToolDefinition | undefined {
  if (broker === undefined) return undefined
  const { ProgramQuestionHandle } = requireRustRuntime() as unknown as {
    ProgramQuestionHandle: new (packet: string) => { free?(): void }
  }
  const host = { broker, timeoutMs, runUserInputEffect }
  return markValidatedControl<ToolDefinition>({
    ...clarificationSchema(interactive),
    awaitsPerson: true,
    async execute(args, { turn, step, callId, signal, concludeTurn }) {
      const handle = new ProgramQuestionHandle(JSON.stringify({ turn, step, callId, args, timeoutMs }))
      try {
        const receipt = await toolFlow("programQuestion", handle, host, signal)
        return toolFlow<import("../../primitives/index.ts").JsonValue>("programReply", handle, receipt, concludeTurn)
      } finally {
        handle.free?.()
      }
    },
  })
}

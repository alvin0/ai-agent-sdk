import type { UserInputBroker, UserInputRequest } from "../../agent/mode/user-input.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { markValidatedControl } from "../../agent/tool/generated-control.ts"
import type { JsonValue } from "../../primitives/index.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { clarificationSchema } from "./run-engine-schema.ts"
import { runUserInputEffect } from "./run-user-input-effect.ts"

interface Question {
  request(): string
  receive(packet: string): string
  free?(): void
}
type Reply = { kind: "answer" | "conclude"; value: JsonValue } | { kind: "failed"; message: string }

/** The generated capability only forwards the validated request to the broker. */
export function programQuestion(
  interactive: boolean, broker: UserInputBroker | undefined, timeoutMs: number | undefined,
): ToolDefinition | undefined {
  if (broker === undefined) return undefined
  const { ProgramQuestionHandle } = requireRustRuntime() as unknown as {
    ProgramQuestionHandle: new (packet: string) => Question
  }
  return markValidatedControl<ToolDefinition>({
    ...clarificationSchema(interactive),
    awaitsPerson: true,
    async execute(args, { turn, step, callId, signal, concludeTurn }) {
      const handle = new ProgramQuestionHandle(JSON.stringify({ turn, step, callId, args, timeoutMs }))
      try {
        const request = JSON.parse(handle.request()) as UserInputRequest
        const receipt = await runUserInputEffect(broker, request, timeoutMs, signal)
        const result = JSON.parse(handle.receive(JSON.stringify(receipt))) as Reply
        if (result.kind === "failed") throw new Error(result.message)
        if (result.kind === "conclude") concludeTurn?.()
        return result.value
      } finally {
        handle.free?.()
      }
    },
  })
}

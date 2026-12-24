import { markValidatedControl } from "../../agent/tool/generated-control.ts"
import { performWire } from "./host-executor.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import type { UserInputBroker, UserInputRequest, UserInputResponse } from "../../agent/mode/user-input.ts"
import { timedScope } from "./run-abort-scope.ts"

type RequestId = UserInputRequest["requestId"]
export type UserInputReceipt =
  | { kind: "answered"; requestId: RequestId; response: UserInputResponse }
  | { kind: "unanswered" | "aborted"; requestId: RequestId }
  | { kind: "failed"; requestId: RequestId; cause: unknown }

/** Use the public broker directly. The Rust run retains its request and validates the receipt. */
export async function runUserInputEffect(
  broker: UserInputBroker, request: UserInputRequest, timeoutMs: number | undefined, parent: AbortSignal,
): Promise<UserInputReceipt> {
  return effectReceipt("question", broker, request, timeoutMs, parent, performWire, { timedScope })
}

/** Host functions for the question control that Rust builds for a program. */
export const programQuestions = { runUserInputEffect, markValidatedControl }

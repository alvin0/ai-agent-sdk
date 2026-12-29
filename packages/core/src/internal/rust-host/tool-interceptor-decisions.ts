import type { PolicyReceipt } from "./run-interceptors.ts"

export function brokerReceipt(answer: unknown): PolicyReceipt {
  return { kind: "broker", answer: typeof answer === "string" ? answer : "" }
}

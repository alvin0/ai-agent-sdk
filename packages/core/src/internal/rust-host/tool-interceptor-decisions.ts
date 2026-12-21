import { toolFlow } from "./tool-host-contract.ts"
import type { PolicyReceipt } from "./run-interceptors.ts"

export function brokerReceipt(answer: unknown): PolicyReceipt {
  return toolFlow("broker", answer)
}

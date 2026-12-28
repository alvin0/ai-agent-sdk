import type { RunAccountingPort } from "../../agent/accounting/contracts.ts"
import type { Publication } from "./run-host-executor.ts"
import { effectReceipt } from "./run-effect-binding.ts"

export function turnAccounting(port: RunAccountingPort, model: string, record = port.recordModelCall) {
  const state = { port, model, operation: undefined }
  return {
    record: record.bind(port),
    publish(packet: Publication): Publication { return effectReceipt("turnEvents", state, packet) },
    fail(error: unknown, aborted: boolean) { effectReceipt("turnFailure", state, error, aborted) },
  }
}

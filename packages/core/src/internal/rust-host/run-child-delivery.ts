import type { NestedToolResult } from "../../agent/tool/nested.ts"
import { observationReceipts } from "./run-observation-effects.ts"
import { performChild } from "./run-child.ts"
import { toolFlow } from "./tool-host-contract.ts"

type Step = { done: true; value: NestedToolResult } | { done: false; pending: Promise<unknown> }

export async function deliverChild(port: object, name: string, packet: unknown): Promise<NestedToolResult> {
  const host = { port, name, packet, performChild, observationReceipts,
    step(child: number, ticket: number, completion: unknown) {
      return { child, ticket, completion, ...(port as { generation(name: string): object }).generation(name),
        at: Date.now() }
    },
  }
  let step = toolFlow<Step>("childStep", host)
  while (!step.done) {
    step = toolFlow("childStep", host, await step.pending, true)
  }
  return step.value
}

import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage, ToolCallId } from "@alvin0/ai-agent-sdk-core"
import { History, type SurfaceOp } from "@alvin0/ai-agent-sdk-core/agent"

function user(text: string) {
  return { kind: "user" as const, message: createUserMessage({
    source: { kind: "user" }, content: [{ type: "text", text }],
  }) }
}

const bad = { kind: "tool-call", callId: ToolCallId("id"), name: " ", rawArguments: "{}" } as const
const replace = { op: "replace", from: 1, to: 1 } as const
function exercise() {
  const history = new History()
  history.append(user("a"))
  history.append(user("b"), replace)
  function batch(surfaceOp: SurfaceOp) {
    try {
      history.appendBatch([{ event: user("c"), surfaceOp }, { event: bad }])
      return null
    } catch (error) {
      return [(error as Error).message, history.entries().length, history.generation()]
    }
  }
  return [batch(replace), batch({ ...replace, to: 2, targets: [1, 2] }), batch({ ...replace, to: 2 })]
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "visibility.json"), "utf8"))

it("rejects an invisible replacement before a later bad event in the same batch", () => {
  expect(exercise()).toEqual(expected)
})

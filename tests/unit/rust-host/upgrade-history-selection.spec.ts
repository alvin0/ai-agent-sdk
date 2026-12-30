import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import { History, type SurfaceOp } from "@alvin0/ai-agent-sdk-core/agent"

function user(text: string) {
  return { kind: "user" as const, message: createUserMessage({
    source: { kind: "user" }, content: [{ type: "text", text }],
  }) }
}

function apply(surfaceOp: SurfaceOp) {
  const journal = new History()
  for (const name of ["a", "b", "c", "d"]) journal.append(user(name))
  try {
    journal.append(user("e"), surfaceOp)
    return [journal.entries().at(-1)?.surfaceOp, journal.surface().map(row => row.seq)]
  } catch (error) {
    return [(error as Error).message, journal.entries().length]
  }
}

function exercise() {
  const select = { op: "replace", from: 1, to: 4, targets: [3, 2] } as const
  return [apply(select), apply({ ...select, to: 2 }), apply({ ...select, targets: [2, 2] })]
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "selection.json"), "utf8"))

it("keeps the enclosing span and the original target order on a sparse replacement", () => {
  expect(exercise()).toEqual(expected)
})

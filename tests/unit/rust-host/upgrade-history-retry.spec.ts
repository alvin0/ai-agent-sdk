import { it, expect } from "vitest"
import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import { History } from "@alvin0/ai-agent-sdk-core/agent"
import { direct } from "./upgrade-direct-fixture"

function user(text: string) {
  return { kind: "user" as const, message: createUserMessage({ source: { kind: "user" },
    content: [{ type: "text", text }] }) }
}

function retry(history: History, refuse: (history: History) => void) {
  let failure = ""
  try { refuse(history) } catch (e) { failure = (e as Error).message }
  const seq = history.append(user("small")).seq
  return [failure, seq, history.snapshot().entries.length]
}

const fresh = () => new History({ maxEntryBytes: 400 })
const big = () => user("x".repeat(500))

it("discards the transaction after a rejected entry, batch, replacement or retention policy", () => {
  const withPrior = fresh()
  withPrior.append(user("prior"))
  const restored = History.fromSnapshot(withPrior.snapshot(), { maxEntryBytes: 400 })
  const aggregate = new History({ maxEntryBytes: 500, maxBytes: 520 })
  expect([
    retry(fresh(), h => h.append(big())),
    retry(withPrior, h => h.append(big())),
    retry(restored, h => h.append(big())),
    retry(fresh(), h => h.appendBatch([{ event: big() }])),
    retry(fresh(), h => h.appendBatch([{ event: user("small") }, { event: big() }])),
    retry(aggregate, h => h.appendBatch([{ event: user("x".repeat(120)) }, { event: user("y".repeat(120)) }])),
    retry(fresh(), h => h.append(user("oops"), { op: "replace", from: 7, to: 9 })),
    retry(fresh(), h => h.configureImageRetention({ keepLatest: -1 })),
  ]).toMatchInlineSnapshot(`
    [
      [
        "history entry exceeds the 400-byte limit",
        1,
        1,
      ],
      [
        "history entry exceeds the 400-byte limit",
        2,
        2,
      ],
      [
        "history entry exceeds the 400-byte limit",
        2,
        2,
      ],
      [
        "history entry exceeds the 400-byte limit",
        1,
        1,
      ],
      [
        "history entry exceeds the 400-byte limit",
        1,
        1,
      ],
      [
        "history reached its 520-byte limit",
        1,
        1,
      ],
      [
        "history replace span must reference an earlier inclusive sequence range",
        1,
        1,
      ],
      [
        "imageRetention.keepLatest must be an integer from 0 to 100000",
        1,
        1,
      ],
    ]
  `)
})

it("starts a direct turn on the same history after a byte limit rejection", async () => {
  const run = direct("runTurn")
  const history = new History({ maxEntryBytes: 2000 })
  expect(() => history.append(user("x".repeat(2100)))).toThrow(RangeError)
  history.append(user("next"))
  await run.run({ history })
  expect([history.entries().map(row => row.event.kind), run.model.requests.length]).toMatchInlineSnapshot(`
    [
      [
        "user",
        "assistant",
      ],
      1,
    ]
  `)
})

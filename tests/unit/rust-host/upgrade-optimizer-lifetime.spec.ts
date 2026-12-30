import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import { History } from "@alvin0/ai-agent-sdk-core/agent"
import { createContextOptimizer } from "@alvin0/ai-agent-sdk-core/memory"
import { createMemorySpillStore } from "@alvin0/ai-agent-sdk-core/tools"

function history() {
  const result = new History()
  for (const text of ["pin", "record".repeat(500), "last"]) {
    const message = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text }] })
    result.append({ kind: "user", message })
  }
  return result
}

function latch() {
  let open = () => {}
  const ready = new Promise<void>(resolve => { open = resolve })
  return { open, ready }
}

async function run(dispose: boolean) {
  const entered = latch()
  let aborted = false
  const owner = createContextOptimizer({ store: createMemorySpillStore(), async archive(_journal, _item, signal) {
    const done = latch()
    signal.addEventListener("abort", () => { aborted = true; done.open() }, { once: true })
    entered.open()
    await done.ready
  } })
  owner.completeMilestone({ throughSeq: 2, id: "one", summary: "done", remainingTurns: 3, compactionCost: 0 })
  const journal = history()
  async function request(source: History, signal = new AbortController().signal) {
    const messages = source.messages()
    const result = await owner.hooks.beforeStep!({ signal, messages, snapshot: source.snapshot(),
      turn: 0, step: 1, emit: async () => {} })
    return result.kind === "reject" ? result.reason : (result.messages ?? messages).length
  }
  const caller = new AbortController()
  const reason = Error("cancelled by caller")
  const pending = request(journal, caller.signal).catch(error => error === reason ? reason.message : "unexpected")
  await entered.ready
  const concurrent = await request(journal)
  if (dispose) owner.dispose()
  else caller.abort(reason)
  const result = await pending
  const again = await request(journal)
  const different = await request(history())
  const metrics = owner.metrics()
  owner.dispose()
  return { concurrent, result, aborted, again, different, metrics }
}

async function exercise() { return [await run(false), await run(true)] }

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "lifetime.json"), "utf8"))

it("scopes one active archive and aborts it on disposal or caller cancellation", async () => {
  expect(await exercise()).toEqual(expected)
})

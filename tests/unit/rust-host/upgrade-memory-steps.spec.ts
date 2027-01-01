import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { type AgentMemory, type AgentSession } from "@alvin0/ai-agent-sdk-core/agent"
import { batch, call, fixture, tool } from "./upgrade-fixture"

const saved = { id: "next", kind: "constraint" as const, content: "Never reset the test inbox" }
const options = { autoCaptureObjective: false }

async function steps() {
  let store!: AgentMemory
  const write = tool(id => {
    if (id === "add") store.remember(saved)
    else store.forget("next")
    return 1
  })
  const f = await fixture({ def: { memory: options, tools: [write] },
    replies: [batch(call("add")), batch(call("remove"))] })
  store = (f.session as AgentSession).memory
  store.remember({ ...saved, id: "kept", content: "Always use the test inbox" })
  await f.run()
  const steps = f.model.requests.map(request => {
    const data = JSON.stringify(request.messages)
    return [data.includes("Always use"), data.includes("Never reset")]
  })
  return { steps, rendered: store.render(256), defaultRender: store.render() }
}

function changed(store: AgentMemory) {
  function reply(read: () => unknown) {
    try { read(); return "ok" }
    catch (error) { return String(error) }
  }
  const reads: string[] = []
  const previous = store.remember({
    get id() { reads.push("id"); return saved.id },
    get kind() { reads.push("kind"); return saved.kind },
    get content() { reads.push("content"); return saved.content },
  })
  const own = { ...saved, get unused(): number { throw Error("read unused") } }
  const replies = [
    reply(() => store.remember(previous)),
    reply(() => store.remember(own)),
    reply(() => store.remember({ ...saved, id: "a b" })),
    reply(() => store.remember({ ...saved, id: "x".repeat(257) })),
    reply(() => store.remember({ ...saved, content: "   " })),
    reply(() => store.render(100)),
  ]
  return { replies, reads, items: store.items().map(item => [item.id, item.kind, item.content]) }
}

async function sample() {
  const f = await fixture({ def: { memory: options } })
  const before = changed((f.session as AgentSession).memory)
  await f.run()
  return { ...await steps(), before, after: changed((f.session as AgentSession).memory) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("renders the latest memory at every request and keeps validation stable", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "memory_steps.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})

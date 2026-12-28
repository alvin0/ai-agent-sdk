import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { AgentMemory, createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { batch, fixture, Script } from "./upgrade-fixture"

class Hidden extends AgentMemory {
  seen = new Set<string>()
  override items() {
    this.seen.add("items")
    return super.items().filter(i => i.kind !== "fact")
  }
  override remember(seed: Parameters<AgentMemory["remember"]>[0]) {
    return super.remember({ ...seed, content: "stored " + seed.content })
  }
  override forget(id: string) {
    this.seen.add("forget")
    return super.forget(id)
  }
  override render(limit?: number) {
    this.seen.add("render " + limit)
    return "filtered " + super.items().length
  }
  override snapshot() {
    this.seen.add("snapshot")
    return super.snapshot()
  }
  override captureOriginalObjective(...args: Parameters<AgentMemory["captureOriginalObjective"]>) {
    this.seen.add("capture")
    return super.captureOriginalObjective(...args)
  }
  override rewriteCapturedObjective(...args: Parameters<AgentMemory["rewriteCapturedObjective"]>) {
    this.seen.add("rewrite")
    return super.rewriteCapturedObjective(...args)
  }
}

function requests(model: Script) {
  return model.requests.map(r => r.messages.map(m => m.content[0]?.type === "text" && m.content[0].text)
    .filter(text => text && (text.includes("filtered") || text.includes("secret"))))
}

it("uses the memory object to capture objectives, render requests and project snapshots", async () => {
  const memory = new Hidden([{ id: "first", kind: "fact", content: "secret" }])
  const f = await fixture({ replies: [batch()], session: { memory }, def: { memory: { maxInjectedChars: 513 } } })
  await f.run()
  memory.forget("first")
  memory.remember({ id: "second", kind: "decision", content: "yes" })
  await f.run("more")
  const items = f.session.snapshot().memory.items.map(i => i.content)
  expect([requests(f.model), items, [...memory.seen].sort()]).toMatchInlineSnapshot(`
    [
      [
        [
          "filtered 2",
        ],
        [
          "filtered 2",
        ],
        [
          "filtered 2",
        ],
      ],
      [
        "hi",
        "stored yes",
      ],
      [
        "capture",
        "forget",
        "items",
        "render 513",
        "snapshot",
      ],
    ]
  `)
})

it("uses separate lead and worker memory filters", async () => {
  const registry = new ModelRegistry(), model = new Script([])
  registry.registerAdapter(["p"], model)
  const agent = (id: string) => defineAgent({ id, instructions: "x", provider: "p", model: "gpt-6-luna" })
  const lead = new Hidden(), worker = new Hidden([{ kind: "fact", content: "secret" }])
  const team = createManagedAgentTeam({ registry, lead: agent("l"), workerTemplate: agent("w"),
    progressUpdates: false, leadSessionOptions: { memory: lead }, workerSessionOptions: { memory: worker } })
  try {
    await team.run("hi")
    await team.spawn({ name: "worker", task: "work" })
    await team.whenQuiet()
    expect([requests(model), lead.seen.has("capture"), worker.seen.has("capture")]).toMatchInlineSnapshot(`
      [
        [
          [
            "filtered 1",
          ],
          [
            "filtered 2",
          ],
        ],
        true,
        true,
      ]
    `)
  } finally { await team.dispose() }
})

it("resumes the saved records and observes methods installed on the resumed session", async () => {
  const registry = new ModelRegistry(), model = new Script([])
  registry.registerAdapter(["p"], model)
  const agent = defineAgent({ id: "a", instructions: "x", provider: "p", model: "gpt-6-luna" })
  const source = agent.createSession({ registry })
  await source.run("first")
  const memory = new Hidden([{ kind: "decision", content: "other" }])
  const options = { registry, snapshot: source.snapshot(), memory }
  const resumed = agent.resumeSession(options)
  await resumed.run("second")
  const store = resumed.memory
  store.render = () => "filtered after resume"
  const items = store.items.bind(store)
  store.items = () => items().filter(m => m.kind !== "objective")
  await resumed.run("third")
  expect([requests(model), store === memory, resumed.snapshot().memory.items.length]).toMatchInlineSnapshot(`
    [
      [
        [],
        [],
        [
          "filtered after resume",
        ],
      ],
      false,
      0,
    ]
  `)
  await resumed.close()
  await source.close()
})

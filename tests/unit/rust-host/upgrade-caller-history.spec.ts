import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { History, createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, fixture, Script } from "./upgrade-fixture"
import { direct, entries } from "./upgrade-direct-fixture"

class Saved extends History {
  written: string[] = []
  read = new Set<string>()
  refuse = ""
  override append(...[event, op]: Parameters<History["append"]>) {
    if (event.kind === this.refuse) throw Error("disk")
    this.written.push([event.kind, op && JSON.stringify(op)].join("/"))
    if (event.kind === "user" && event.message.source.kind === "user") {
      return super.append({ ...event, message: { ...event.message, content: [{ type: "text", text: "saved" }] } }, op)
    }
    return super.append(event, op)
  }
  override appendBatch(writes: Parameters<History["appendBatch"]>[0]) {
    this.written.push(writes.map(w => w.event.kind).join("+"))
    return super.appendBatch(writes)
  }
  override messages() {
    this.read.add("messages")
    return super.messages().map(m => m.role === "user"
      ? { ...m, content: [{ type: "text" as const, text: "filtered" }] } : m)
  }
  override entries() { this.read.add("entries"); return super.entries() }
  override generation() { this.read.add("generation"); return super.generation() }
  override surface() { this.read.add("surface"); return super.surface() }
  override snapshot() { this.read.add("snapshot"); return super.snapshot() }
}
async function result(run: Promise<unknown>, history: Saved, model: Script) {
  let failure
  try { await run } catch (error) { failure = (error as Error).message }
  return [failure, history.written.join(" "), history.entries().map(e => e.event.kind).join(" "),
    model.requests.map(r => r.messages.filter(m => m.source.kind === "user").map(m => JSON.stringify(m.content[0])))]
}

it("uses public appends and reads for direct runs", async () => {
  const cases = []
  for (const entry of entries) for (const refuse of ["", "tool-result"]) {
    const f = direct(entry, [batch()])
    const history = new Saved()
    history.refuse = refuse
    history.append(f.history.entries()[0]!.event)
    cases.push(await result(f.run({ history }), history, f.model))
  }
  expect(cases.map(row => JSON.stringify(row).match(/.{1,72}/g))).toMatchInlineSnapshot(`
    [
      [
        "[null,"user/ assistant/ tool-call/ tool-result/ assistant/","user assist",
        "ant tool-call tool-result assistant",[["{\\"type\\":\\"text\\",\\"text\\":\\"fi",
        "ltered\\"}"],["{\\"type\\":\\"text\\",\\"text\\":\\"filtered\\"}"]]]",
      ],
      [
        "["disk","user/ assistant/ tool-call/","user assistant tool-call",[["{\\"t",
        "ype\\":\\"text\\",\\"text\\":\\"filtered\\"}"]]]",
      ],
      [
        "[null,"user/ assistant/ tool-call/ tool-result/ assistant/","user assist",
        "ant tool-call tool-result assistant",[["{\\"type\\":\\"text\\",\\"text\\":\\"fi",
        "ltered\\"}"],["{\\"type\\":\\"text\\",\\"text\\":\\"filtered\\"}"]]]",
      ],
      [
        "["disk","user/ assistant/ tool-call/","user assistant tool-call",[["{\\"t",
        "ype\\":\\"text\\",\\"text\\":\\"filtered\\"}"]]]",
      ],
    ]
  `)
})

it("retains writes from earlier calls when persistence fails", async () => {
  const history = new Saved()
  const f = await fixture({ replies: [batch()], session: { history } })
  history.refuse = "tool-result"
  expect(await result(f.run(), history, f.model)).toMatchInlineSnapshot(`
    [
      "disk",
      "user/ assistant/ tool-call/",
      "user assistant tool-call",
      [
        [
          "{"type":"text","text":"filtered"}",
        ],
      ],
    ]
  `)
})

it("uses public reads, queued input and compaction writes", async () => {
  const history = new Saved()
  const f = await fixture({ replies: [answer("long ".repeat(600))], session: { history }, def: {
    compaction: { auto: false, retainTokens: 1, maxInputTokens: 1000 },
  } })
  f.session.inject("one")
  await f.session.runPending()
  await f.run("more")
  await f.session.compact()
  const snap = f.session.snapshot()
  expect([history.written.join(" "), [...history.read].sort().join(" "),
    snap.history.entries.map(e => e.event.kind).join(),
    f.model.requests.map(r => r.messages.filter(m => m.source.kind === "user").map(m => JSON.stringify(m.content[0])))])
    .toMatchInlineSnapshot(`
      [
        "user/ assistant/ user/ assistant/ compaction-start/ compaction-summary+user+compaction-end",
        "entries generation messages snapshot surface",
        "user,assistant,user,assistant,compaction-start,compaction-summary,user,compaction-end",
        [
          [
            "{"type":"text","text":"filtered"}",
          ],
          [
            "{"type":"text","text":"filtered"}",
            "{"type":"text","text":"filtered"}",
          ],
          [
            "{"type":"text","text":"saved"}",
            "{"type":"text","text":"saved"}",
          ],
        ],
      ]
    `)
})

it("persists lead and worker writes separately", async () => {
  const lead = new Saved(), worker = new Saved()
  const registry = new ModelRegistry()
  const model = new Script([])
  registry.registerAdapter(["p"], model)
  const agent = (id: string) => defineAgent({ id, instructions: "x", provider: "p", model: "gpt-6-luna" })
  const options = { leadSessionOptions: { history: lead }, workerSessionOptions: { history: worker } }
  const team = createManagedAgentTeam({ registry, lead: agent("lead"), workerTemplate: agent("worker"), ...options })
  try {
    await team.run("hello")
    await team.spawn({ name: "a", task: "go" })
    await team.whenQuiet()
    expect([lead.written, worker.written, model.requests.map(r =>
      r.messages.filter(m => m.role === "user").map(m => JSON.stringify(m.content[0])?.match(/.{1,72}/g)))])
      .toMatchInlineSnapshot(`
        [
          [
            "user/",
            "assistant/",
            "user/",
          ],
          [
            "user/",
            "assistant/",
          ],
          [
            [
              [
                "{"type":"text","text":"<task-memory>\\nRetained context is background fro",
                "m earlier work. Newer user messages supersede conflicting objectives or ",
                "constraints below. Follow the latest request and its output format.\\n- o",
                "bjective [original-objective]: \\"hello\\"\\n</task-memory>"}",
              ],
              [
                "{"type":"text","text":"filtered"}",
              ],
            ],
            [
              [
                "{"type":"text","text":"<task-memory>\\nRetained context is background fro",
                "m earlier work. Newer user messages supersede conflicting objectives or ",
                "constraints below. Follow the latest request and its output format.\\n- o",
                "bjective [original-objective]: \\"go\\"\\n</task-memory>"}",
              ],
              [
                "{"type":"text","text":"filtered"}",
              ],
            ],
          ],
        ]
      `)
  } finally { await team.dispose() }
})

it("lets an application filter snapshots supplied to hooks and callers", async () => {
  const history = new class extends History {
    override snapshot() { return { ...super.snapshot(), entries: [] } }
  }()
  const seen: number[] = []
  const f = await fixture({ session: { history, hooks: {
    beforeStep(context: { snapshot: { entries: unknown[] } }) { seen.push(context.snapshot.entries.length) },
    onTurnEnd(context: { snapshot: { entries: unknown[] } }) { seen.push(context.snapshot.entries.length) },
  } } })
  await f.run()
  expect([...seen, f.session.snapshot().history.entries.length, history.entries().length]).toMatchInlineSnapshot(`
    [
      0,
      0,
      0,
      2,
    ]
  `)
})

it("allows another run after a failed append or read", async () => {
  const results = []
  for (const method of ["user", "assistant", "messages"]) {
    let refused = method
    const history = new class extends History {
      override append(...args: Parameters<History["append"]>) {
        if (args[0].kind === refused) throw Error("disk")
        return super.append(...args)
      }
      override messages() {
        if (refused === "messages") throw Error("read")
        return super.messages()
      }
    }()
    const f = await fixture({ session: { history } })
    try { await f.run() } catch (e) {
      const error = e as Error & { code: string; cause: Error }
      results.push([method, error.code, error.message, error.cause?.message])
    }
    refused = ""
    results.push([(await f.run("again")).text, history.entries().map(e => e.event.kind).join(" ")])
  }
  expect(results).toMatchInlineSnapshot(`
    [
      [
        "user",
        "AGENT_RUN_FAILED",
        "disk",
        "disk",
      ],
      [
        "ok",
        "user assistant",
      ],
      [
        "assistant",
        "AGENT_RUN_FAILED",
        "disk",
        "disk",
      ],
      [
        "ok",
        "user user assistant",
      ],
      [
        "messages",
        "AGENT_RUN_FAILED",
        "read",
        "read",
      ],
      [
        "ok",
        "user user assistant",
      ],
    ]
  `)
})

function filtered(request: Script["requests"][number]) {
  return request.messages.some(m => m.content.some(b => b.type === "text" && b.text === "filtered"))
}

it("applies a history filter in each agent mode", async () => {
  const rows = []
  for (const mode of ["basic", "deep", "deep-human-in-loop"]) {
    const history = new Saved()
    const f = direct("runAgent")
    history.append(f.history.entries()[0]!.event)
    await f.run({ history, mode, maxTurns: 2, finalizeSteps: 0, userInput: { async request() { return "yes" } } })
    rows.push([mode, history.written.join(" ").match(/.{1,75}/g), f.model.requests.map(filtered)])
  }
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        "basic",
        [
          "user/ assistant/",
        ],
        [
          true,
        ],
      ],
      [
        "deep",
        [
          "user/ assistant/ user/ user/ assistant/ user/ assistant/ assistant/{"op":"r",
          "eplace","from":7,"to":7,"targets":[7]}",
        ],
        [
          true,
          true,
          true,
        ],
      ],
      [
        "deep-human-in-loop",
        [
          "user/ assistant/ user/ user/ assistant/ user/ assistant/ assistant/{"op":"r",
          "eplace","from":7,"to":7,"targets":[7]}",
        ],
        [
          true,
          true,
          true,
        ],
      ],
    ]
  `)
})

it("flushes multiple injected inputs in one public batch", async () => {
  const history = new Saved()
  const f = await fixture({ slow: true, replies: [batch()], session: { history } })
  let once = true
  f.model.beforeChunk = () => {
    if (!once) return
    once = false
    f.session.inject("next")
    f.session.inject("last")
  }
  await f.run()
  expect([history.written, history.entries().map(e => e.event.kind).join(" ")]).toMatchInlineSnapshot(`
    [
      [
        "user/",
        "assistant/",
        "tool-call/",
        "tool-result/",
        "user+user",
        "assistant/",
      ],
      "user assistant tool-call tool-result user user assistant",
    ]
  `)
})

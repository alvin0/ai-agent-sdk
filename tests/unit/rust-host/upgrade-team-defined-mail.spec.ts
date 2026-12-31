// Reference 0.1.19. A defined session can be driven directly or by the team's wake queue.
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry, type GenerateOptions } from "@alvin0/ai-agent-sdk-core"
import { createDefinedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, Script } from "./upgrade-fixture"

function member(name: string, model: Script) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], model)
  const agent = defineAgent({ id: name, provider: "offline", model: "gpt-6-luna",
    mode: "basic", instructions: "Private " + name, compaction: false })
  return { agent, registry, sessionOptions: { conversationId: name + "-chat" } }
}

function fields(r: GenerateOptions) {
  return r.messages.flatMap(({ content }) => typeof content === "string" ? [content] : content.flatMap(block => {
    if (block.type === "text") return [block.text]
    if (block.type === "tool-result") return block.content.flatMap(part => part.type === "text" ? [part.text] : [])
    return []
  }))
}

function command(name: string, args: object) {
  return batch(call(name, name, JSON.stringify(args)))
}

async function sample() {
  const target = "auditor"
  const manager = new Script([
    command("list_agents", {}),
    command("send_message", { target, message: "Background" }),
    command("followup_task", { target, message: "Inspect" }),
    command("wait_agents", { targets: [target] }),
    command("get_agent_result", { target }),
    answer("done"),
  ])
  const worker = new Script([answer("checked"), answer("next")])
  const lead = member("author", manager)
  const defined = createDefinedAgentTeam({ team: { id: "desk" },
    registry: lead.registry, members: [lead, member(target, worker)] })
  try {
    const response = await defined.run("author", "ask")
    const again = await defined.run(target, "also")
    const messages = defined.team.messages()
    expect(new Set(messages.map(m => m.id)).size).toBe(2)
    const normalize = (value: string) => messages.reduce(
      (text, message, i) => text.replaceAll(message.id, "id-" + i),
      value.replace(/"waitedMs": \d+/g, '"waitedMs": 0'),
    )
    const last = manager.requests.at(-1)
    if (!last) throw new Error("No lead requests")
    return {
      replies: [response.text, again.text],
      tools: worker.requests.at(0)?.tools?.map(t => t.name),
      inputs: worker.requests.map(request => fields(request).map(normalize)),
      results: fields(last).slice(1).map(normalize),
      events: defined.team.messages().map(m => [m.sender, m.target, m.delivery]),
      members: defined.team.snapshot().members.map(m => [m.name, m.status, m.runs, m.modelCalls]),
    }
  } finally { await defined.team.dispose() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("delivers quiet context before the active request and waits for the team's run", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "team_defined_mail.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})

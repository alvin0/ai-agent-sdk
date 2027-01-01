import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createAgentRuntime } from "@alvin0/ai-agent-sdk-core"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { answer, Script } from "./upgrade-fixture"

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json")
const path = join(directory, "team_wake_receipt.json")
const names = ["lead", "peer"] as const

async function runtimeWake(close: boolean) {
  const order: string[] = []
  const response = () => { order.push("request"); return answer("ok") }
  const model = new Script([response, response])
  model.onResolve = () => order.push("resolve")
  const plugin = defineModelProviderPlugin({ id: "fixture", family: "fixture", displayName: "Fixture",
    routes: ["fixture"], setup(host) { host.registerAdapter(model) } })
  const runtime = await createAgentRuntime({ providers: [plugin] })
  const team = runtime.team({ id: "group", members: names.map(name => ({
    name, role: name, agent: runtime.agent({ id: name, instructions: "Answer.",
      model: { provider: "fixture", id: "gpt-6-luna" } }),
  })) })
  try {
    await team.sendMessage({ from: "lead", target: "peer", message: "peer task", delivery: "wakeup" })
    order.push("received")
    if (close) await team.close()
    else await team.run("lead", "lead task")
    order.push("done")
    return { order, sources: model.requests.map(r => r.messages[0]?.source?.kind) }
  } finally {
    await team.close()
    await runtime.close()
  }
}

it("delivers the receipt before peer lookup and allows close to prevent the request", async () => {
  const expected = JSON.parse(readFileSync(path, "utf8"))
  expect(await runtimeWake(true)).toEqual(expected.close)
  expect(await runtimeWake(false)).toEqual(expected.run)
})

import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createAgentRuntime } from "@alvin0/ai-agent-sdk-core"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { Script } from "./upgrade-fixture"

async function activation(mode: "empty" | "release" | "conflict" | "reclaim") {
  const first = new Script([])
  const next = new Script([])
  const plugin = defineModelProviderPlugin({ id: "p", family: "p", displayName: "Fixture", routes: ["x"],
    setup(registry) {
      const handle = registry.registerAdapter(first, mode === "empty" ? [] : ["x"])
      if (mode !== "conflict") handle.replace([])
      if (mode === "reclaim") handle.replace(["x"])
      else registry.registerAdapter(next, ["x"])
    } })
  try {
    const runtime = await createAgentRuntime({ providers: [plugin] })
    try {
      const agent = runtime.agent({ id: "a", instructions: "x", model: { provider: "x", id: "gpt-6-luna" } })
      const session = agent.createSession()
      try {
        const answer = await session.run("go")
        return { text: answer.text, first: first.requests.length, next: next.requests.length }
      } finally { await session.close() }
    } finally { await runtime.close() }
  } catch (error) {
    if (!(error instanceof Error)) throw error
    return { code: Reflect.get(error, "code") as string, message: error.message }
  }
}

async function sample() {
  return { release: await activation("release"), reclaim: await activation("reclaim"),
    empty: await activation("empty"), conflict: await activation("conflict") }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("distinguishes an empty registration from releasing all of a provider's routes", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "provider_release.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})

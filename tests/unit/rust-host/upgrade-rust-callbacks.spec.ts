import { readFileSync } from "node:fs"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { Script, answer, batch, call } from "./upgrade-fixture"

const path = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const fixture = JSON.parse(readFileSync(path, "utf8")) as Record<string, unknown>

it.each(["allow", "deny", "replace"] as const)("shares %s callback order with Rust", async decision => {
  const log: string[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["mock"], new Script([batch(call("w1", "weather", '{"city":"Hue"}')), answer("21 C")]))
  const weather = defineTool({
    name: "weather", description: "Weather of a city", parameters: { type: "object" },
    execute(input) {
      log.push((input as { city: string }).city === (decision === "replace" ? "Hanoi" : "Hue") ? "execute" : "bad city")
      return "21 C"
    },
  })
  const agent = defineAgent({ id: "helper", provider: "mock", model: "m-1",
    instructions: "Be short.", tools: [weather] })
  const session = agent.createSession({ registry,
    hooks: {
      async beforeStep() { log.push("beforeStep"); return { kind: "proceed" } as const },
      async afterToolBatch() { log.push("afterToolBatch") },
    },
    interceptors: [{ name: "review", rewritesArguments: () => decision === "replace", async before(input) {
      log.push(`before ${input.toolName}`)
      if (decision === "replace") {
        input.replaceArgs?.({ city: "Hanoi" })
        return { kind: "allow" } as const
      }
      return { kind: "ask", reason: "location" } as const
    } }],
    approvals: { async request(request) {
      log.push(`request ${request.toolName} ${request.reason}`)
      return decision === "allow" ? "allow" : "deny"
    } },
  })
  try {
    const { text, outcome } = await session.run("Weather in Hue?")
    expect({ log, text, steps: outcome.steps, toolCalls: outcome.toolCalls }).toEqual(fixture[decision])
  } finally { await session.close() }
})

function guardedSession(log: string[], decision: string, started: () => void) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["mock"], new Script([batch(call("w1", "weather", '{"city":"Hue"}')), answer("21 C")]))
  const weather = defineTool({
    name: "weather", description: "Weather of a city", parameters: { type: "object" },
    parse(value) {
      if (typeof (value as { city?: string }).city !== "string") throw new Error("city required")
      return value
    },
    execute() { log.push("execute"); return "21 C" },
  })
  const agent = defineAgent({ id: "helper", provider: "mock", model: "m-1",
    instructions: "Be short.", tools: [weather] })
  return agent.createSession({ registry, interceptors: [{
    name: "review", rewritesArguments: () => decision === "invalidRewrite", async before(input) {
      log.push("before")
      if (decision === "invalidRewrite") {
        input.replaceArgs?.({})
        return { kind: "allow" } as const
      }
      return { kind: "ask", reason: "location" } as const
    },
  }], ...decision === "cancelApproval" && { approvals: {
    request(_, signal) {
      log.push("request")
      started()
      return new Promise<"abort">(resolve => signal!.addEventListener("abort", () => {
        log.push("cancel")
        resolve("abort")
      }, { once: true }))
    },
  } } })
}

it.each(["noApprover", "invalidRewrite", "cancelApproval"])("shares %s with Rust", async decision => {
  const log: string[] = []
  const abort = new AbortController()
  let start!: () => void
  const started = new Promise<void>(resolve => { start = resolve })
  const session = guardedSession(log, decision, start)
  try {
    const run = session.run("Weather in Hue?", { signal: abort.signal })
    if (decision === "cancelApproval") {
      await started
      abort.abort("stop")
      await expect(run).rejects.toMatchObject({ code: "AGENT_RUN_FAILED" })
      expect({ log, interrupted: true }).toEqual(fixture[decision])
    } else {
      const { text, outcome } = await run
      expect({ log, text, steps: outcome.steps, toolCalls: outcome.toolCalls }).toEqual(fixture[decision])
    }
  } finally { await session.close() }
})

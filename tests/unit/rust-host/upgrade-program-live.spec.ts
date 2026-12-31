// Reference 0.1.19. A source can change its tools between turns of one session.
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { codeMode, type CodeModeExecutor } from "@alvin0/ai-agent-sdk-code-mode"
import { defineToolSource } from "@alvin0/ai-agent-sdk-core/tools"
import { answer, batch, call, fixture, tool } from "./upgrade-fixture"

async function sample(visible = false) {
  const names = ["read", "search", ""]
  let revision = 0
  const events: unknown[] = []
  const executor: CodeModeExecutor = {
    id: "record",
    async execute(request, bridge) {
      const result = await bridge.call("read", {})
      events.push([request.catalog.map(t => t.name), result.ok ? result.value : result.code])
      return { logs: [], result: "ok" }
    },
  }
  const source = defineToolSource({
    id: "live",
    snapshot() {
      const name = names[revision]
      return { revision: String(revision), tools: name ? [tool(() => 17, name)] : [] }
    },
  })
  const other = defineToolSource({
    id: "also", snapshot() { return { revision: "0", tools: [tool(() => 3, "public")] } },
  })
  const replies = names.flatMap((_, n) => [batch(call("p" + n, "run_code", '{"code":"check"}')), answer()])
  const f = await fixture({ runtime: true, replies, def: {
    tools: [tool(() => 1, "local")], toolSources: visible ? [source, other] : [source],
    experimentalCodeMode: {
      provider: codeMode({ executor }), allow: [{ source: "live" }], exposure: visible ? "both" : "code-only",
    },
  } })
  for (const name of names) {
    await f.run("check " + name)
    revision++
  }
  return { events, tools: f.model.requests.map(r => r.tools?.map(t => t.name)) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("refreshes code-only grants for a live session without granting stale tools", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "program_live.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})

it("keeps an exposed source in its original position after replacement", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "program_order.json"), "utf8"))
  expect(await sample(true)).toEqual(expected)
})

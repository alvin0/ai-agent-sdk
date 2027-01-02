import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { codeMode, type CodeModeExecutor } from "@alvin0/ai-agent-sdk-code-mode"
import { createQuickJsCodeExecutor } from "@alvin0/ai-agent-sdk-code-mode-quickjs"
import { answer, batch, call, fixture, tool } from "./upgrade-fixture"

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"

async function sample() {
  const trace: unknown[] = []
  for (const mode of ["async", "sync"] as const) {
    const builtIn = createQuickJsCodeExecutor({ mode })
    trace.push([builtIn.id, builtIn.callStyle])
    await builtIn.close?.()
  }
  const executor: CodeModeExecutor = {
    id: "application",
    async execute(request, bridge) {
      trace.push(["call", request.catalog.map(entry => entry.name)])
      const off = request.waits?.(value => { trace.push(["wait", value]) })
      const first = await bridge.call("review", {})
      off?.()
      const second = await bridge.call("review", {})
      trace.push([first.ok, second.ok])
      return { logs: [], result: "ok" }
    },
    async close() { trace.push("closed") },
  }
  const provider = codeMode({ executor })
  trace.push([executor.id, provider.id])
  const f = await fixture({
    def: { tools: [tool(() => 1, "review")], experimentalCodeMode: { provider } },
    session: {
      approvals: { async request() { trace.push("approval"); return "allow" } },
      interceptors: [{ name: "inspect", before({ toolName }: { toolName: string }, next: () => unknown) {
        return toolName === "review" ? { kind: "ask", reason: "check" } : next()
      } }],
    },
    replies: [batch(call("p", "run_code", '{"code":"review"}')), answer()],
  })
  await f.run()
  await f.session.close()
  trace.push("session closed")
  await executor.close?.()
  return trace
}

it("exposes the executor id, wait transitions and caller-owned close", async () => {
  const events = await sample()
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "program_waits.json"), "utf8"))
  expect(events).toEqual(expected)
})

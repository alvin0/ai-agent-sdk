import { expect, it } from "vitest"
import { createCodeModeTool } from "@alvin0/ai-agent-sdk-code-mode"
import { batch, call, fixture, rejected, sleep, tool } from "./upgrade-fixture"

it("publishes the parent call before a cancelled child's span", async () => {
  const control = new AbortController()
  const child = tool(async () => {
    control.abort(Error("stop"))
    await sleep(5)
    return 1
  }, "child")
  const code = createCodeModeTool({ executor: { id: "fixture", async execute(_, bridge) {
    await bridge.call("child", {})
    return { logs: [], result: "done" }
  } } })
  const f = await fixture({ control, replies: [batch(call("a", code.name, '{"code":"go"}'))],
    def: { tools: [code, child] },
    session: { experimentalPrograms: [{ tool: code.name, allow: ["child"], maxCalls: 1 }] } })
  await rejected(f.run())
  const events = f.events.map(event => event.type)
  expect(events.slice(events.lastIndexOf("tool-call"))).toMatchInlineSnapshot(`
    [
      "tool-call",
      "span-start",
      "span-end",
      "tool-result",
      "span-end",
      "step-end",
      "span-end",
      "turn-end",
      "agent-end",
    ]
  `)
})

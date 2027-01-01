import { expect, it } from "vitest"
import { createCodeModeTool } from "@alvin0/ai-agent-sdk-code-mode"
import { defineTool } from "@alvin0/ai-agent-sdk-core/tools"
import { batch, call, fixture, type Event } from "./upgrade-fixture"
import { gate } from "./team-script-fixture"

it.each([false, true])("orders child approval messages (broker waits for the reader %s)", async slow => {
  const seen = gate()
  const log: string[] = []
  const child = defineTool({
    name: "child", description: "child", parameters: { type: "object" },
    execute() { log.push("body"); return 7 },
  })
  const code = createCodeModeTool({
    executor: { id: "fixture", async execute(_, bridge) {
      await bridge.call(child.name, {})
      return { logs: [], result: "done" }
    } },
  })
  const lifecycleHooks = Object.fromEntries(["PermissionRequest", "Notification", "PermissionDenied"].map(name =>
    [name, [{ async handler() { log.push(name); return { systemMessage: name } } }]]))
  const f = await fixture({
    def: { mode: "basic", tools: [child, code] },
    replies: [batch(call("a", code.name, '{"code":"go"}'))],
    session: {
      lifecycleHooks, experimentalPrograms: [{ tool: code.name, allow: [child.name], maxCalls: 1 }],
      approvals: { async request() {
        log.push("broker")
        if (slow) await seen.passed()
        return "deny"
      } },
      interceptors: [{ name: "review", before({ toolName }: { toolName: string }, next: () => unknown) {
        return toolName === child.name ? { kind: "ask", reason: "allow?" } : next()
      } }],
    },
    event(e: Event & { message?: unknown }) {
      if (e.type === "hook-system-message") log.push("!" + String(e.message))
      if (e.type === "approval-request") {
        log.push(e.type)
        seen.open()
      }
    },
  })
  await f.run()
  expect(log).toEqual([
    "PermissionRequest", "Notification", "!PermissionRequest", "broker",
    "!Notification",
    ...(slow ? ["approval-request", "PermissionDenied"] : ["PermissionDenied", "approval-request"]),
    "!PermissionDenied",
  ])
})

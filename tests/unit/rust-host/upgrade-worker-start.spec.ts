import { expect, it } from "vitest"
import { createAgentRuntime, defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createDefinedAgentTeam, createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { Script } from "./upgrade-fixture"

const model = "gpt-6-luna"
const agent = (id: string) => defineAgent({ id, instructions: "Answer.", provider: "p", model })
const usage = { usagePolicy: { onMissing: "estimate" as const } }
const limits = { eventBufferLimits: { maxEvents: 0 } }
const fail = () => { throw new Error("refusal") }

function fixture() {
  const registry = new ModelRegistry(), adapter = new Script([])
  registry.registerAdapter(["p"], adapter)
  return { registry, adapter }
}

async function worker(options: object, context: "fresh" | "fork", again?: "send" | "followup") {
  const { registry, adapter } = fixture()
  const team = createManagedAgentTeam({ registry, lead: agent("lead"), workerTemplate: agent("peer"),
    progressUpdates: false, ...options })
  try {
    await team.spawn({ name: "w", task: "work", context })
    await team.whenQuiet()
    if (again === "send") {
      await team.team.sendMessage({ from: "lead", target: "w", message: "more", delivery: "wakeup" })
    } else if (again) await team.team.followup("lead", "w", "more")
    await team.whenQuiet()
    await team.team.whenIdle("w")
    const row = team.workers()[0]
    const report = JSON.stringify(team.team.messages()).includes(row?.error ?? "missing")
    return [row?.status, row?.error, report, adapter.requests.length, await team.closeWorker("w")]
  } catch (e) {
    return (e as Error).message
  } finally {
    await team.dispose()
  }
}

it("settles worker start errors and releases the slot and the lead", async () => {
  const results = []
  for (const options of [{ workerSessionOptions: usage }, { workerSessionOptions: limits },
    { workerSessionOptionsFactory: fail }, { lifecycleHooks: { SubagentStart: [{ handler: fail }] } }]) {
    for (const context of ["fresh", "fork"] as const) results.push(await worker(options, context))
  }
  expect(results).toMatchInlineSnapshot(`
    [
      [
        "failed",
        "estimate usage policy requires an estimator with a non-empty id",
        true,
        0,
        "failed",
      ],
      [
        "failed",
        "estimate usage policy requires an estimator with a non-empty id",
        true,
        0,
        "failed",
      ],
      [
        "failed",
        "maxEvents must be a positive safe integer",
        true,
        0,
        "failed",
      ],
      [
        "failed",
        "maxEvents must be a positive safe integer",
        true,
        0,
        "failed",
      ],
      "refusal",
      "refusal",
      [
        "completed",
        undefined,
        false,
        1,
        "completed",
      ],
      [
        "completed",
        undefined,
        false,
        1,
        "completed",
      ],
    ]
  `)
})

it("can wake a worker after a refused run and close it again", async () => {
  const options = { workerSessionOptions: usage }
  expect([await worker(options, "fresh", "send"), await worker(options, "fork", "followup")])
    .toMatchInlineSnapshot(`
      [
        [
          "failed",
          "estimate usage policy requires an estimator with a non-empty id",
          true,
          0,
          "failed",
        ],
        [
          "failed",
          "estimate usage policy requires an estimator with a non-empty id",
          true,
          0,
          "failed",
        ],
      ]
    `)
})

it("completes a defined member's idle wait after a refused start", async () => {
  const { registry } = fixture()
  const team = createDefinedAgentTeam({ registry, members: [{ agent: agent("lead"), role: "lead" },
    { agent: agent("peer"), sessionOptions: limits }] })
  const result = await team.run("peer", "go").catch((e: Error) => e.message)
  await team.team.whenIdle("peer")
  expect(result).toMatchInlineSnapshot(`"maxEvents must be a positive safe integer"`)
})

it("closes a runtime team after a member's start hook throws", async () => {
  const provider = defineModelProviderPlugin({ id: "p", family: "p", displayName: "P",
    routes: ["p"], setup(host) { host.registerAdapter(new Script([])) } })
  const runtime = await createAgentRuntime({ providers: [provider] })
  const lead = runtime.agent({ id: "lead", instructions: "Answer.", model: { provider: "p", id: model },
    lifecycleHooks: { SessionStart: [{ handler: fail }] } })
  const team = runtime.team({ id: "group", members: [{ name: "lead", agent: lead }] })
  try {
    const result = await team.run("lead", "go").then(r => r.text, (e: Error) => e.message)
    expect(result).toMatchInlineSnapshot(`"ok"`)
  } finally {
    await team.close()
    await runtime.close()
  }
})

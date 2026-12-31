// Reference 0.1.19. A lost wake or transport acknowledgement must not prevent disposal.
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { AgentTeam, type TeamSessionPort } from "../../../packages/core/src/agent/team/index.ts"
import { gate, openScript } from "./team-script-fixture.ts"

function port(id: string): TeamSessionPort {
  return {
    definition: { id }, conversationId: id + "-chat", isRunning: false,
    inject: () => 1, whenIdle: async () => undefined, runPending: async () => undefined,
  }
}

async function result(task: () => unknown) {
  try {
    await task()
    return null
  } catch (failure) {
    const { message, code } = failure as Error & { code?: string }
    return [code ?? null, message]
  }
}

async function drain(mode: "remote" | "local" | "idle") {
  const team = new AgentTeam({ id: "offline", disposeTimeoutMs: 25 })
  team.attach(port("lead"), { name: "lead" })
  const entered = gate(), release = gate()
  if (mode === "remote") {
    team.linkAgent({ name: "peer", transport: {
      protocol: "test", agentId: "remote",
      async send() {
        entered.open()
        await release.passed()
        throw new Error("late")
      },
    } })
  } else {
    team.attach({ ...port("peer"), runPending: () => {
      entered.open()
      return release.passed()
    } }, { name: "peer" })
  }
  const posted = mode === "idle" ? null : result(() => team.followup("lead", "peer", "work"))
  if (posted) await entered.passed()
  const cancel = await result(() => team.cancel("peer"))
  const close = await result(() => team.dispose())
  const again = await result(() => team.dispose())
  release.open()
  await posted
  const disposed = await result(() => team.attach(port("new"), { name: "new" }))
  return { mode, cancel, close, again, disposed }
}

async function invalid(option: string) {
  const team = option.startsWith("team.")
  const settings = { [option.replace(/^team\./, "")]: 0 }
  const error = await result(async () => {
    const session = openScript({}, team ? { team: settings } : settings)
    await session.team.dispose()
    await session.team.team.dispose()
  })
  return { option, error }
}

async function sample() {
  const limits = []
  for (const option of ["team.disposeTimeoutMs", "team.observerTimeoutMs",
    "closeTimeoutMs", "observerTimeoutMs", "spawnTimeoutMs", "workerTimeoutMs"]) {
    limits.push(await invalid(option))
  }
  return { limits, cases: [await drain("idle"), await drain("local"), await drain("remote")] }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("bounds both member cancellation and disposal and preserves repeated diagnostics", async () => {
  expect(await sample()).toEqual(JSON.parse(readFileSync(join(dirname(parity), "team_drain.json"), "utf8")))
})

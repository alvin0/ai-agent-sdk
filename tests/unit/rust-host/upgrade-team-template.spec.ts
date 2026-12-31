// Record template-only worker options and cancellation during the session factory on 0.1.19.
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineTool } from "../../../packages/core/src/agent/index.ts"
import { gate, openScript } from "./team-script-fixture.ts"

function tool(name: string, events: string[]) {
  return defineTool({
    name, description: name, parameters: { type: "object" },
    execute() {
      events.push(name)
      return "ok"
    },
  })
}

async function template() {
  const log: string[] = []
  const { team, requests } = openScript({ one: [["extra", {}]], two: [["base", {}]] }, {
    workerSessionOptions: { tools: [tool("base", log)] },
    async workerSessionOptionsFactory({ name }: { name: string }) {
      log.push(name)
      return { conversationId: "id-" + name, tools: name === "one" ? [tool("extra", log)] : undefined }
    },
  })
  try {
    for (const name of ["one", "two"]) {
      await team.spawn({ name, task: "work" })
      await team.awaitWorker(name)
    }
    const calls = requests.map(r => r.tools?.map(t => t.name).filter(n => ["base", "extra"].includes(n)))
    const members = team.team.members().filter(m => m.name !== "lead").map(m => [m.name, m.conversationId])
    return { log, calls, members }
  } finally { await team.dispose(); await team.team.dispose() }
}

async function aborted() {
  const entered = gate(), release = gate(), controller = new AbortController()
  const { team, requests } = openScript({}, {
    async workerSessionOptionsFactory() {
      entered.open()
      await release.passed()
      return { conversationId: "late" }
    },
  })
  try {
    const setup = team.spawn({ name: "pending", task: "work" }, controller.signal).then(
      () => null, (error: Error) => error.message,
    )
    await entered.passed()
    controller.abort(new Error("change of plan"))
    release.open()
    const error = await setup
    return { error, workers: team.workers().map(w => w.name), calls: requests.length }
  } finally { await team.dispose(); await team.team.dispose() }
}

async function sample() {
  return { template: await template(), aborted: await aborted() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("uses worker session options on a template and drops late setup after cancellation", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "team_template.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})

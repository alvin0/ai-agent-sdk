// Disposal and observer ownership of an explicitly detached managed session.
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { AgentTeam } from "../../../packages/core/src/agent/team/index.ts"
import { defineTool } from "../../../packages/core/src/agent/index.ts"
import { openScript } from "./team-script-fixture.ts"

async function exercise(mode: string) {
  const log: string[] = []
  const observe = (source: string) => ({ type }: { type: string }) => { log.push(source + "." + type) }
  const { team } = openScript({}, {
    progressUpdates: false,
    workerSessionOptions: {
      onEvent: observe("session"),
      lifecycleHooks: { SessionEnd: [{ async handler() { log.push("end") } }] },
    },
    ...mode === "close" && { onWorkerEvent: (_: string, event: { type: string }) => observe("team")(event) },
  })
  try {
    await team.spawn({ name: "reader", task: "work" })
    await team.awaitWorker("reader")
    await team.whenQuiet()
    if (mode === "detach") team.team.detach("reader")
    if (mode === "close") await team.closeWorker("reader")
    if (mode === "remove") team.removeWorker("reader")
    await team.dispose()
    return { log, workers: team.workers().map(worker => [worker.name, worker.status]) }
  } finally { await team.dispose(); await team.team.dispose() }
}

async function surface() {
  const port = new AgentTeam({ id: "caller" })
  const tools = port.toolsFor.bind(port)
  const log: string[] = []
  port.toolsFor = (...args) => args[0] === "reader" ? [defineTool({
    name: "send_message", description: "Special", parameters: { type: "object" },
    execute() { log.push("executed"); return "accepted" },
  })] : tools(...args)
  const instructions = port.instructionsFor.bind(port)
  port.instructionsFor = name => name === "reader" ? "Project-Delta managed worker 'reader'" : instructions(name)
  const { team, requests } = openScript({ reader: [["send_message", {}]] }, { team: port, modelToolSurface: "legacy" })
  try {
    await team.spawn({ name: "reader", task: "work" })
    await team.awaitWorker("reader")
    const request = requests[0]!
    const system = request.system ?? ""
    const selected = request.tools?.map(tool => [tool.name, "description" in tool ? tool.description : undefined])
    return { log, selected, prompt: system.includes("Project-Delta"), own: system.includes("Work.") }
  } finally { await team.dispose(); await port.dispose() }
}

async function sample() {
  return {
    surface: await surface(), detach: await exercise("detach"), close: await exercise("close"),
    remove: await exercise("remove"), dispose: await exercise("dispose"),
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("retains transferred worker outcomes and ends owned sessions once", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "team_transfer.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})

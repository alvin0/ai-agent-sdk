import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { openScript } from "./team-script-fixture"

async function sample() {
  const controls = [
    ["wait_agents", { targets: ["w", "w"] }],
    ["wait_agents", { targets: ["w"] }],
    ["wait_agents", { targets: [], timeout_ms: 1 }],
    ["wait_agents", { timeout_ms: 0 }],
    ["close_agent", { target: "absent" }],
    ["send_input", { target: "absent", message: "more" }],
  ] as const
  const rows = []
  for (const call of controls) {
    const { team, inputs } = openScript({ lead: [call] })
    try {
      const result = await team.run("go")
      rows.push({ call, replies: inputs.filter(item => item.startsWith("= ")), text: result.text })
    } finally { await team.dispose() }
  }
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("returns an ordinary tool response when the lead supplies invalid control arguments", async () => {
  const expected = readFileSync(join(dirname(parity), "team_control_arguments.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})

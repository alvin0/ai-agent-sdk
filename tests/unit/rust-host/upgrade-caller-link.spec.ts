import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"

it("links a transport with just send and keeps member name diagnostics", async () => {
  const agent = (id: string) => defineAgent({ id, instructions: "x", provider: "p", model: "gpt-6-luna" })
  const managed = createManagedAgentTeam({ registry: new ModelRegistry(), lead: agent("lead"),
    workerTemplate: agent("worker"), progressUpdates: false })
  const { team } = managed
  const result: unknown[] = []
  for (const name of ["peer", "", " ", "1peer", null]) {
    const transport = { async send() { return { kind: "completed", text: "ok" } } }
    try {
      const unlink = team.linkAgent((name === null ? null : { name, transport, description: "far" }) as never)
      result.push(JSON.parse(JSON.stringify(team.members().find(member => member.name === name))))
      unlink()
    } catch (error) {
      result.push([(error as Error).name, (error as Error).message])
    }
  }
  await managed.dispose()
  expect(result).toMatchInlineSnapshot(`
    [
      {
        "deliveries": [
          "wakeup",
        ],
        "description": "far",
        "kind": "remote",
        "name": "peer",
        "role": "peer",
        "status": "idle",
      },
      [
        "TypeError",
        "A2A member name must be a non-empty string",
      ],
      [
        "TypeError",
        "A2A member name must be a non-empty string",
      ],
      [
        "TypeError",
        "A2A member name must start with a letter and contain only letters, digits, _ or -",
      ],
      [
        "TypeError",
        "Cannot read properties of null (reading 'name')",
      ],
    ]
  `)
})

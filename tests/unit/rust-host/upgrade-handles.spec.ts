import { expect, it } from "vitest"
import { openScript } from "./team-script-fixture"
import { fixture, skills, tool } from "./upgrade-fixture"

it("keeps a detached lead's old history and memory usable after reset and close", async () => {
  const { team } = openScript({})
  const { lead } = team
  await lead.run("first")
  const { history, memory } = lead
  const read = () => [history.entries().length, memory.items().map(item => item.content)]
  await Promise.all([team.dispose(), team.dispose()])
  await lead.run("second")
  memory.remember({ kind: "fact", content: "before" })
  const before = read()
  lead.reset()
  await lead.run("last")
  await Promise.all([lead.close(), lead.close()])
  await team.dispose()
  memory.remember({ kind: "fact", content: "after" })
  expect([before, read(), lead.history.entries().length, lead.memory.items().length]).toMatchInlineSnapshot(`
    [
      [
        4,
        [
          "first",
          "before",
        ],
      ],
      [
        4,
        [
          "first",
          "before",
          "after",
        ],
      ],
      2,
      1,
    ]
  `)
})

it("keeps application stores mutable while preparing logged code tools", async () => {
  const spillStore = {
    async save() { throw Error("save") },
    async read() { throw Error("read") },
    async search() { return [] },
  }
  const source = { kind: "tool-source", apiVersion: 1, id: "source",
    snapshot() { return { revision: "1", tools: [tool(undefined, "other")] } } }
  const provider = { id: "local", createTool({ name }: { name: string }) { return tool(undefined, name) } }
  const { session } = await fixture({ runtime: true,
    def: { toolSources: [source], experimentalCodeMode: { exposure: "both", provider } },
    session: { skills: skills(async () => []), spillStore },
  })
  await session.run("hi")
  await session.close()
  expect(Object.isFrozen(spillStore)).toBe(false)
})

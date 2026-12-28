import { expect, it } from "vitest"
import { fixture } from "./upgrade-fixture"

it("keeps the agent display name separate from its id on a session span", async () => {
  const names: unknown[] = []
  const f = await fixture({
    def: { name: "Application helper" },
    event(event) {
      const span = event as unknown as { attributes?: Record<string, unknown> }
      const fields = span.attributes
      if (fields?.["gen_ai.agent.id"]) names.push([fields["gen_ai.agent.id"], fields["gen_ai.agent.name"]])
    },
  })
  await f.run()
  expect(names).toMatchInlineSnapshot(`
    [
      [
        "a",
        "Application helper",
      ],
    ]
  `)
})

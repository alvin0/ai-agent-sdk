import { expect, it } from "vitest"
import { direct } from "./upgrade-direct-fixture"
import { tool } from "./upgrade-fixture"

it("counts clarification schemas in direct deep-mode program requests", async () => {
  const requests = []
  for (const mode of ["deep", "deep-human-in-loop"]) {
    const f = direct("runAgent")
    f.tools.register(tool(undefined, "child"))
    const userInput = { async request() { return "yes" } }
    const experimentalPrograms = [{ tool: "t", allow: ["child"], maxCalls: 1 }]
    await f.run({ mode, userInput, experimentalPrograms, maxTurns: 1 })
    requests.push(f.model.requests.map(r => r.tools?.map(t => t.name)))
  }
  expect(requests).toMatchInlineSnapshot(`
    [
      [
        [
          "t",
          "child",
          "submit_result",
          "request_user_input",
        ],
        [
          "t",
          "child",
          "submit_result",
          "request_user_input",
        ],
      ],
      [
        [
          "t",
          "child",
          "submit_result",
          "request_user_input",
        ],
        [
          "t",
          "child",
          "submit_result",
          "request_user_input",
        ],
      ],
    ]
  `)
})

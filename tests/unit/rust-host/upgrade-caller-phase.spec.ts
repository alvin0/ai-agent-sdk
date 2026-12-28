import { expect, it } from "vitest"
import { direct } from "./upgrade-direct-fixture"
import { answer } from "./upgrade-fixture"

it.each(["deep", "deep-human-in-loop"])("counts a structured final request before another check in %s", async mode => {
  const outputFormat = { type: "json_schema", name: "amount", schema: { type: "object",
    properties: { n: { type: "number" } }, required: ["n"], additionalProperties: false } }
  const f = direct("runAgent", Array.from({ length: 10 }, () => answer('{"n":3}')))
  const seen: string[] = []
  const validateOutput = (value: { n: number }) => { seen.push(String(value.n)) }
  await f.run({ mode, outputFormat, maxTurns: 4, validateOutput, userInput: { async request() { return "ok" } } })
  expect([seen, f.model.requests.map(r => [
    r.outputFormat?.type, JSON.stringify(r.messages).includes("2 work steps remain"),
  ])]).toMatchInlineSnapshot(`
    [
      [
        "3",
        "3",
        "3",
      ],
      [
        [
          "text",
          false,
        ],
        [
          "json_schema",
          false,
        ],
        [
          "text",
          true,
        ],
        [
          "json_schema",
          true,
        ],
        [
          "text",
          true,
        ],
        [
          "json_schema",
          true,
        ],
      ],
    ]
  `)
})

import { expect, it } from "vitest"
import { fail } from "./upgrade-fixture"
import { direct, entries } from "./upgrade-direct-fixture"

it.each(entries)("exposes an edited request failure in the %s terminal outcome", async entry => {
  const run = direct(entry, [fail()])
  const seen: unknown[] = []
  const outcome = await run.run({ hooks: {
    onRequestError({ failure }: { failure: { message: string } }) {
      failure.message = "filtered"
      return "fail"
    },
    onTurnEnd({ outcome }: { outcome: { reason: unknown } }) {
      seen.push(outcome.reason)
    },
  } })
  expect([seen, Reflect.get(outcome!, "reason")]).toMatchInlineSnapshot(`
    [
      [
        {
          "failure": {
            "code": "SERVER",
            "message": "filtered",
            "retryable": false,
          },
          "kind": "error",
        },
      ],
      {
        "failure": {
          "code": "SERVER",
          "message": "filtered",
          "retryable": false,
        },
        "kind": "error",
      },
    ]
  `)
})

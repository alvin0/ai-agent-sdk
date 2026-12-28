import { expect, it } from "vitest"
import { batch } from "./upgrade-fixture"
import { direct } from "./upgrade-direct-fixture"

interface Input {
  step: number
  scope: object
  current?: { text: string }
  touches: { toolName: string }[]
}

it("shares writable tool touches across context resolvers for the same step", async () => {
  const log: unknown[] = []
  const a = {
    id: "a",
    resolve({ step, scope, current, touches }: Input) {
      log.push([step, Object.isFrozen(scope), Reflect.set(touches, "extra", 1)])
      if (current) log.push(Reflect.set(current, "text", "private"))
      if (touches[0]) touches[0].toolName = "changed"
      return { revision: "v", text: "public" }
    },
  }
  const b = {
    id: "b",
    resolve({ touches }: Input) {
      log.push([Reflect.get(touches, "extra"), touches[0]?.toolName])
    },
  }
  const { run, model } = direct("runTurn", [batch()])
  await run({ config: { provider: "p", model: "gpt-6-luna" }, contextSections: [a, b] })
  log.push(JSON.stringify(model.requests.at(-1)?.messages).includes("private"))
  expect(log).toMatchInlineSnapshot(`
    [
      [
        0,
        true,
        true,
      ],
      [
        1,
        undefined,
      ],
      [
        1,
        true,
        true,
      ],
      true,
      [
        1,
        "changed",
      ],
      false,
    ]
  `)
})

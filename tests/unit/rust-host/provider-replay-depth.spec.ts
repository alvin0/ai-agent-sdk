import { readFileSync } from "node:fs"
import { expect, it } from "vitest"
import { read } from "./provider-depth-fixture"

interface Replay {
  name: Parameters<typeof read>[0]
  body: string
  ok: unknown[]
  bad: unknown[]
}

function replace(text: string, count: number) {
  return text.replace('"extra-value"', "[".repeat(count) + "1" + "]".repeat(count))
}

it("rejects oversized replay state like a malformed event, preserving earlier data and usage", async () => {
  const fixture = readFileSync("rust/consumer/tests/event_data_depth.json", "utf8")
  const { replay } = JSON.parse(fixture) as { replay: Replay[] }
  expect(replay).toHaveLength(6)
  for (const row of replay) {
    const expected = JSON.stringify(row.ok)
    expect(expected).toContain('"extra-value"')
    const accepted = await read(row.name, replace(row.body, 126))
    expect(accepted.trace, row.body).toEqual(JSON.parse(replace(expected, 126)))
    expect(JSON.stringify(row.bad)).toContain("MALFORMED_RESPONSE")
    for (const depth of [127, 200]) {
      const failed = await read(row.name, replace(row.body, depth))
      expect(failed.trace, row.body).toEqual(row.bad)
    }
  }
})

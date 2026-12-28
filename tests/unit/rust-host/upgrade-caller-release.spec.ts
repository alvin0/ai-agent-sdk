import { spawnSync } from "node:child_process"
import { fileURLToPath } from "node:url"
import { expect, it } from "vitest"

it("releases closed sessions, teams, runtime owners and providers", () => {
  const path = fileURLToPath(new URL("./upgrade-gc-fixture.ts", import.meta.url))
  const result = spawnSync(process.execPath, ["--expose-gc", "--experimental-strip-types", path], {
    encoding: "utf8", timeout: 60_000,
  })
  expect(result.status, result.stderr).toBe(0)
  const { growth, counts } = JSON.parse(result.stdout) as { growth: number; counts: Record<string, number> }
  expect(growth, "retained KiB per closed runtime").toBeLessThan(10)
  expect(counts).toMatchInlineSnapshot(`
    {
      "closed": 0,
      "closed adapter": 0,
      "closed provider": 0,
      "dropped": 0,
      "dropped adapter": 0,
      "dropped provider": 0,
      "exporter": 0,
      "session": 0,
      "team": 0,
    }
  `)
}, 90_000)

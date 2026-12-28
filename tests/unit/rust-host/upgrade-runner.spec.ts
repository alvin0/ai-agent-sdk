import { execFileSync } from "node:child_process"
import { expect, it } from "vitest"

function run(mode: string) {
  return JSON.parse(execFileSync(process.execPath, ["--experimental-vm-modules",
    "tests/unit/rust-host/upgrade-runner-fixture.ts", mode],
  { encoding: "utf8", timeout: 20000, env: { ...process.env, NODE_OPTIONS: "" } }).trim())
}

it("runs the package through a CommonJS transform without import.meta", () => {
  expect(run("cjs")).toMatchInlineSnapshot(`
    [
      true,
      true,
      true,
      "ok",
      true,
      [
        "ok",
      ],
    ]
  `)
}, 25000)

it("keeps tool inputs, errors, promises and results in the importing realm", () => {
  expect(run("vm")).toMatchInlineSnapshot(`
    [
      true,
      true,
      true,
      "ok",
      true,
      [
        "ok",
      ],
    ]
  `)
}, 25000)

it("loads the package and streams in a worker with a 64 MiB old generation", () => {
  expect(run("worker")).toMatchInlineSnapshot(`
    [
      true,
      true,
      true,
      "ok",
      true,
      [
        "ok",
      ],
    ]
  `)
}, 25000)

it("runs the web entry in a worker without a native carrier", () => {
  expect(run("web")).toMatchInlineSnapshot(`
    [
      true,
      true,
      true,
      "ok",
      true,
      [
        "ok",
      ],
    ]
  `)
}, 25000)

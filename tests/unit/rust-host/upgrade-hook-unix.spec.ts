import { commandHook, loadHooksSettings } from "@alvin0/ai-agent-sdk-hooks-node"
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"

import { fixture } from "./upgrade-fixture"

async function shell(script: string, cwd: string, timeoutMs = 2500) {
  const hook = commandHook<"SessionStart">({ command: "/bin/sh", args: ["-c", script], projectDir: cwd, timeoutMs })
  try {
    await hook({ hookEventName: "SessionStart", source: "startup", signal: new AbortController().signal })
    return null
  } catch (error) {
    if (!(error instanceof Error)) throw error
    return error.message
  }
}

function settings(projectDir: string) {
  const command = { type: "command", command: "/bin/sh", args: ["-c", "echo ok"] }
  const handlers = ["^start(up)?$", "^start(up)?$", "^[a-z]+$", "replaced�", "resume|startup"].map(matcher =>
    ({ matcher, hooks: [{ ...command, async: matcher.startsWith("^start") }] }))
  const bytes = Buffer.from(JSON.stringify({ hooks: { SessionStart: handlers } }))
  const index = bytes.indexOf("�")
  expect(index).toBeGreaterThan(0)
  writeFileSync(join(projectDir, "hooks.json"), Buffer.concat([
    bytes.subarray(0, index), Buffer.from([255]), bytes.subarray(index + 3),
  ]))
  const diagnostics: string[] = []
  const entries = loadHooksSettings({
    projectDir, files: ["hooks.json"], onDiagnostic: d => diagnostics.push(d.message),
  }).SessionStart ?? []
  return { diagnostics, matchers: entries.map(entry => String(entry.matcher)),
    background: entries.map(entry => entry.async) }
}

async function background() {
  const calls: string[] = []
  const messages: unknown[] = []
  let release = () => {}
  const ready = new Promise<void>(resolve => { release = resolve })
  const f = await fixture({
    session: { lifecycleHooks: { SessionStart: [
      { matcher: /^resume$/, handler: () => { calls.push("miss") } },
      { matcher: /^start(up)?$/, async: true, handler: async ({ signal }: { signal: AbortSignal }) => {
        calls.push("start")
        await ready
        calls.push(signal.aborted ? "aborted" : "answer")
        return { systemMessage: "notice", additionalContext: "carried", continue: false, stopReason: "ignored" }
      } },
    ] } },
    event: event => {
      if (event.type === "hook-system-message" && "message" in event) messages.push(event.message)
    },
  })
  const text = [(await f.run()).text]
  calls.push("first")
  release()
  await new Promise<void>(resolve => setImmediate(resolve))
  text.push((await f.run("again")).text)
  const context = f.model.requests.map(req => JSON.stringify(req).includes("carried"))
  return { calls, messages, text, context }
}

async function exercise() {
  const dir = mkdtempSync(join(tmpdir(), "hook-termination-"))
  try {
    const killed = await shell("kill -KILL $$", dir)
    const terminated = await shell("kill -TERM $$", dir)
    const timeout = await shell("(: > ready && /bin/sleep 0.6 && : > leaked) & wait", dir, 250)
    await new Promise<void>(resolve => setTimeout(resolve, 750))
    expect(existsSync(join(dir, "ready"))).toBe(true)
    return { killed, terminated, timeout, leaked: existsSync(join(dir, "leaked")),
      settings: settings(dir), background: await background() }
  } finally { rmSync(dir, { recursive: true, force: true }) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "hook_unix.json"), "utf8"))
it.skipIf(process.platform === "win32")("reports signals, stops descendants and decodes settings", async () => {
  expect(await exercise()).toEqual(expected)
})

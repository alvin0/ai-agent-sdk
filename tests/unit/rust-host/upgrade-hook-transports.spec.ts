import { commandHook, httpHook, loadHooksSettings } from "@alvin0/ai-agent-sdk-hooks-node"
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { createServer } from "node:http"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"

const start = { hookEventName: "SessionStart", source: "startup", signal: new AbortController().signal } as const
async function capture(run: () => unknown) {
  try {
    return await run() ?? null
  } catch (error) {
    if (!(error instanceof Error)) throw error
    return { error: error.message }
  }
}

async function commands() {
  const log: unknown[] = []
  const program = (script: string, options: { timeoutMs?: number; maxOutputBytes?: number } = {}) =>
    capture(() => commandHook<"SessionStart">({
      command: process.execPath, args: ["-e", script], onDiagnostic: d => log.push(d), ...options,
    })(start))
  const context = await program("process.stdin.on('data', row => console.log(JSON.parse(row).source))")
  const message = await program("console.log(JSON.stringify({systemMessage:'ready',unknown:1}))")
  const failure = await program("console.error('failed');process.exitCode=7")
  const overflow = await program("console.log('abcdef')", { maxOutputBytes: 4 })
  const blocked = await program("console.error('stop');process.exitCode=2")
  const timeout = await program("setTimeout(() => {},3000)", { timeoutMs: 50 })
  return { context, message, failure, overflow, blocked, timeout, log }
}

async function http() {
  const log: unknown[] = []
  const replies = ['{"systemMessage":"ready"}', "not JSON", "", "error", "abcdef"]
  const server = createServer(async (req, res) => {
    let text = ""
    for await (const bytes of req) text += String(bytes)
    const data: { source: string; hook_event_name: string; cwd: string } = JSON.parse(text)
    log.push([req.method, data.source, data.hook_event_name, data.cwd === process.cwd(),
      req.headers["x-test"], req.headers["content-type"]])
    const reply = replies.shift()
    res.writeHead(reply === "error" ? 503 : 200)
    res.end(reply)
  })
  await new Promise<void>(resolve => server.listen(0, "127.0.0.1", resolve))
  try {
    const addr = server.address()
    if (!addr || typeof addr === "string") throw Error("loopback")
    const url = "http://127.0.0.1:" + addr.port
    const call = (maxOutputBytes = 100) => capture(() =>
      httpHook<"SessionStart">({ url, maxOutputBytes,
        headers: { "X-Test": "val$IGNORED", "Content-Type": "text/plain" } })(start))
    const results = [await call(), await call(), await call(), await call(), await call(4)]
    return { results, log }
  } finally {
    server.closeAllConnections()
    await new Promise<void>(resolve => server.close(() => resolve()))
  }
}

async function settings() {
  const projectDir = mkdtempSync(join(process.cwd(), "hooks-test-"))
  try {
    const spec = { type: "command", command: process.execPath, args: ["-e", "console.log('loaded')"] }
    const hooks = { SessionStart: [{ matcher: "startup", hooks: [spec, spec, { type: "unknown" }] }] }
    writeFileSync(join(projectDir, "one.json"), "\uFEFF" + JSON.stringify({ hooks }))
    const log: string[] = []
    const entries = loadHooksSettings({
      projectDir, files: ["one.json"], onDiagnostic: d => log.push(d.message),
    }).SessionStart ?? []
    const rows = []
    for (const entry of entries) rows.push([entry.matcher, await entry.handler(start)])
    return { log, rows }
  } finally {
    rmSync(projectDir, { recursive: true, force: true })
  }
}

async function exercise() {
  return { commands: await commands(), http: await http(), settings: await settings() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "hook_transports.json"), "utf8"))
it("runs local command, HTTP and settings handlers with the same wire fields and limits", async () => {
  expect(await exercise()).toEqual(expected)
})

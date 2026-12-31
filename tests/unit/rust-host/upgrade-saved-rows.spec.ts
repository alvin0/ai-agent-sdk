import { readFileSync } from "node:fs"
import { mkdir, mkdtemp, rm, utimes, writeFile } from "node:fs/promises"
import { tmpdir } from "node:os"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createAgentRuntime, createUserMessage, defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { History } from "@alvin0/ai-agent-sdk-core/agent"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { fileSystemSkillProviderPlugin } from "@alvin0/ai-agent-sdk-skill-filesystem"
import { Script, tool } from "./upgrade-fixture"

type Snapshot = ReturnType<ReturnType<typeof defineAgent>["createSession"]>["snapshot"]
type Case = "memory" | "summary" | "images" | "skill"
function archive(name: Case): ReturnType<Snapshot> {
  const path = dirname(process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json")
  return JSON.parse(readFileSync(join(path, "stored_sessions.json"), "utf8"))[name]
}

function open(snapshot: ReturnType<Snapshot>, adapter: Script) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], adapter)
  return defineAgent({ id: "saved", instructions: "Review.", model: "gpt-6-luna", provider: "p",
    compaction: false, memory: { autoCaptureObjective: false }, tools: [tool()] }).resumeSession({ registry, snapshot })
}

async function restored(name: Case, decorate: (s: ReturnType<Snapshot>) => void) {
  const snapshot = archive(name)
  decorate(snapshot)
  const model = new Script([])
  const session = open(snapshot, model)
  try {
    const before = session.snapshot()
    const message = createUserMessage({ source: { kind: "app", producer: "log" },
      content: [{ type: "text", text: "note" }] })
    const entry = { kind: "user" as const, message, tag: "local" }
    session.history.append(entry)
    const result = await session.run("continue")
    const after = session.snapshot()
    const rows = after.history.entries.slice(0, snapshot.history.entries.length)
    const local = after.history.entries.at(snapshot.history.entries.length)
    return { before: JSON.stringify(before.history) === JSON.stringify(snapshot.history),
      after: JSON.stringify(rows) === JSON.stringify(snapshot.history.entries),
      local: Reflect.get(local?.event ?? {}, "tag") ?? null, text: result.text,
      memory: after.memory.items.map(item => ({ content: item.content, extra: Reflect.has(item, "external") })),
      promptCount: model.requests.length, oldImage: JSON.stringify(after).includes("YQ==") }
  } finally { await session.close() }
}

type Change = (s: ReturnType<Snapshot>) => void
async function broken(name: Case, change: Change) {
  const snapshot = archive(name)
  change(snapshot)
  try {
    const session = open(snapshot, new Script([]))
    await session.close()
    return null
  } catch (error) {
    if (!(error instanceof Error)) throw error
    return [error.name, error.message]
  }
}

function replace(name: Case, kind: string, patch: object) {
  return broken(name, ({ history }) => {
    const row = history.entries.find(r => r.event.kind === kind)
    Object.assign(row!.event, patch)
  })
}

async function envelopes() {
  const saved = archive("memory")
  for (const layer of [saved, saved.history, saved.memory]) Object.assign(layer, { own: 1 })
  const session = open(saved, new Script([]))
  try {
    const again = session.snapshot()
    return [again, again.history, again.memory].map(layer => Object.hasOwn(layer, "own"))
  } finally { await session.close() }
}

async function pending() {
  const stored = archive("skill")
  Object.assign(stored, { skills: { activated: [{ id: "review", provider: "inline", source: "app" }] } })
  const session = open(stored, new Script([]))
  try { return JSON.stringify(session.snapshot().skills) === JSON.stringify(stored.skills) }
  finally { await session.close() }
}

async function legacyFile(root: string) {
  const target = join(root, "review")
  const file = join(target, "SKILL.md")
  await mkdir(target)
  await writeFile(file, [
    "---", "name: review", "description: Review a change.", "---", "# Review", "Check the source.", "",
  ].join("\n"))
  await utimes(file, 1700000000, 1700000000)
  const text = JSON.stringify(archive("skill")).replaceAll("<fixture>", () => JSON.stringify(root).slice(1, -1))
  const input: ReturnType<Snapshot> = JSON.parse(text)
  const skills = [fileSystemSkillProviderPlugin({ roots: [{ path: root, source: "project-agents" }] })]
  const adapter = new Script([])
  const plugin = defineModelProviderPlugin({ id: "p", family: "p", displayName: "Fixture",
    routes: ["p"], setup(registry) { registry.registerAdapter(adapter) } })
  const runtime = await createAgentRuntime({ providers: [plugin] })
  try {
    const agent = runtime.agent({ id: "saved", instructions: "Review.", model: { provider: "p", id: "gpt-6-luna" },
      compaction: false, skills })
    const session = agent.resumeSession(input)
    try {
      const result = await session.run("continue")
      const loaded = JSON.stringify(adapter.requests).includes("Check the source.")
      const locator = session.snapshot().skills?.activated[0]?.locator
      return { text: result.text, loaded, keys: Object.keys(locator ?? {}) }
    } finally { await session.close() }
  } finally { await runtime.close() }
}

async function skill() {
  const root = await mkdtemp(join(tmpdir(), "archived-skill-"))
  try { return await legacyFile(root) }
  finally { await rm(root, { recursive: true, force: true }) }
}

function retained() {
  const { history } = archive("images")
  const row = history.entries[1]!
  Object.assign(row, { owner: "a" })
  Object.assign(row.event, { imageKey: "a.png" })
  const restored = History.fromSnapshot(history, {}, { keepLatest: 0, persist: "drop-pruned" })
  const entry = restored.snapshot().entries[1]!
  Object.assign(row, { label: "n".repeat(1024) })
  let limit = ""
  try { History.fromSnapshot(history, { maxEntryBytes: 1024 }) }
  catch (error) {
    if (!(error instanceof Error)) throw error
    limit = error.message
  }
  return { owner: Reflect.get(entry, "owner"), key: Reflect.get(entry.event, "imageKey"),
    image: JSON.stringify(entry).includes("YQ=="), limit }
}

async function sample() {
  const rows = await restored("memory", ({ history }) => {
    for (const row of history.entries) {
      Object.assign(row, { createdAt: "2026-01-01T00:00:00.000Z" })
      Object.assign(row.event, { tag: { code: row.seq }, ['"key']: "own" })
    }
  })
  const replacement = await restored("summary", ({ history }) => {
    for (const { surfaceOp } of history.entries) {
      if (typeof surfaceOp === "object") Object.assign(surfaceOp, { label: "local" })
    }
  })
  const memory = await restored("memory", snapshot => {
    Object.assign(snapshot.memory.items[0]!, { external: true, content: " Use pnpm.\n" })
  })
  const images = await restored("images", () => {})
  const wrong = await broken("memory", ({ history }) => {
    for (const { event } of history.entries) {
      if (event.kind === "tool-result") Object.assign(event.message.content[0]!, { toolCallId: "missing" })
    }
  })
  return { file: await skill(), layers: await envelopes(), rows, replacement, memory, images, wrong,
    pending: await pending(), retained: retained(),
    date: await replace("summary", "compaction-start", { at: "yesterday" }),
    summary: await replace("summary", "compaction-summary", { compactionId: "orphan" }),
    end: await replace("summary", "compaction-end", { compactionId: "orphan" }) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("resumes archived sessions and checks broken entries at admission", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "saved_rows.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})


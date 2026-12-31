// Team storage was introduced after 0.1.19. Reference: native TypeScript with 223ad99f.
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  defineMemoryStore, type MemoryBinding, type MemoryLoadResult,
} from "../../../packages/core/src/memory"
import { gate, openScript } from "./team-script-fixture"

type Fault = "load" | "save" | "hang-load" | "hang-save" | "stale"
function journal(fault?: Fault) {
  const rows = new Map<string, MemoryLoadResult>()
  const calls: unknown[] = []
  const entered = gate()
  let aborted = false
  function stall(signal: AbortSignal): Promise<never> {
    signal.addEventListener("abort", () => { aborted = true })
    entered.open()
    return new Promise(() => {})
  }
  const store = defineMemoryStore({
    id: "shared",
    async load(key, { signal }) {
      calls.push(["load", key])
      if (fault === "load") throw new Error("offline")
      if (fault === "hang-load") return stall(signal)
      return rows.get(key)
    },
    async commit({ key, expectedRevision, snapshot }, { signal }) {
      calls.push(["commit", key, expectedRevision])
      if (fault === "save") throw new Error("offline")
      if (fault === "hang-save") return stall(signal)
      if ((rows.get(key)?.revision ?? null) !== expectedRevision) throw new Error("conflict")
      if (fault === "stale" && expectedRevision !== null) return { revision: expectedRevision }
      const revision = String(calls.length)
      rows.set(key, { revision, snapshot })
      return { revision }
    },
  })
  function open(id = "red", requirement: MemoryBinding["requirement"] = "required") {
    const binding: MemoryBinding = { bindingId: "facts", scope: { kind: "team", namespace: "tenant" },
      store, requirement }
    const { team, requests } = openScript({ alpha: [["memory_note", { kind: "fact", text: "worker note" }]] }, {
      team: { id }, memory: { binding, maxItems: 2 },
      roles: [{ name: "blind", description: "Review independently.", memory: "off" }],
    })
    const write = (text: string) => team.consolidateMemory(() => ({ kind: "fact", text }))
    async function close() { await team.dispose(); await team.team.dispose() }
    return { team, write, close, requests }
  }
  return { calls, open, entered, aborted: () => aborted }
}

async function outcome(operation: Promise<unknown>) {
  try {
    await operation
    return "ok"
  } catch (error) {
    const { code, message } = error as Error & { code?: string }
    return { code: code ?? null, message }
  }
}

async function isolation() {
  const { open, calls } = journal()
  const first = open(), stale = open(), other = open("blue")
  try {
    await stale.team.run("read first")
    const commits = await Promise.all([outcome(first.write("one")), outcome(first.write("two"))])
    const conflict = await outcome(stale.write("obsolete"))
    const full = await outcome(first.write("overflow"))
    await other.write("separate")
    await first.close()
    const restored = open()
    try {
      let notes: unknown
      await outcome(restored.team.consolidateMemory(entries => {
        notes = entries.map(({ id, author, text }) => [id, author, text])
        return { kind: "decision", text: "no room" }
      }))
      return { calls, notes, commits, conflict, full }
    } finally { await restored.close() }
  } finally { await first.close(); await stale.close(); await other.close() }
}

async function interrupted(fault: "hang-load" | "hang-save") {
  const { open, entered, aborted, calls } = journal(fault)
  const { close, write } = open()
  const pending = outcome(write("pending"))
  await entered.passed()
  await close()
  return { fault, calls, result: await pending, aborted: aborted() }
}

async function failed(fault: Fault, requirement: MemoryBinding["requirement"]) {
  const { open, calls } = journal(fault)
  const { close, write } = open("red", requirement)
  try {
    const results = [await outcome(write("first")), await outcome(write("second"))]
    return { fault, requirement, calls, results }
  } finally { await close() }
}

async function fork() {
  const { open, calls } = journal()
  const lead = open()
  const { team, requests } = lead
  const shared = { task: "review", fork: "memory" as const }
  let projected: string[]
  try {
    await lead.write("shared note")
    await team.run("private history")
    const index = requests.length
    await team.spawn({ ...shared, name: "alpha" })
    await team.awaitWorker("alpha")
    projected = requests.slice(index).map(request => JSON.stringify(request.messages))
  } finally { await lead.close() }
  const restored = open()
  try {
    const blind = await outcome(restored.team.spawn({ ...shared, role: "blind" }))
    const conflict = await outcome(restored.team.spawn({ ...shared, context: "fork" }))
    let notes: unknown
    await outcome(restored.team.consolidateMemory(entries => {
      notes = entries.map(({ author, text }) => [author, text])
      return { kind: "decision", text: "no room" }
    }))
    return { blind, conflict, calls, notes, private: projected.some(t => t.includes("private history")),
      shared: projected.some(t => t.includes("shared note")), updated: projected.some(t => t.includes("worker note")) }
  } finally { await restored.close() }
}

async function exercise() {
  const errors = []
  for (const fault of ["load", "save", "stale"] as const) {
    errors.push(await failed(fault, "required"), await failed(fault, "best-effort"))
  }
  return { reference: "native TypeScript (shared memory since 223ad99f)", errors, fork: await fork(),
    isolation: await isolation(),
    close: [await interrupted("hang-load"), await interrupted("hang-save")] }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("serializes revisions, isolates identities and stops hung shared-memory operations at close", async () => {
  expect(await exercise()).toEqual(JSON.parse(readFileSync(join(dirname(parity), "team_shared_store.json"), "utf8")))
})

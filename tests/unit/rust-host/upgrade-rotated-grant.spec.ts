import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  completeBrowserLogin, createBrowserAuthorization, memoryCodexAuthStore, memoryCodexCredentialStore,
  refreshCodexTokens, runDeviceCodeLogin, type CodexAuthStore, type CodexCredentialStore,
} from "@alvin0/ai-agent-sdk-provider-codex"
import type { SdkLogger } from "@alvin0/ai-agent-sdk-core/provider"

import { runCopilotDeviceLogin } from "@alvin0/ai-agent-sdk-provider-copilot"

const issuer = "https://offline.invalid"
const clientId = "fixture"
const tokens = { id_token: "fake-id", access_token: "fake-access", refresh_token: "fake-next" }
const prior = { tokens: { ...tokens, refresh_token: "fake-old" }, loginId: "fake-login" }
const logger: SdkLogger = { child: () => logger, trace() {}, debug() {}, info() {}, warn() {}, error() {}, fatal() {} }

function cancelAtEnd(stop: AbortController, events: string[], bodyData: object = tokens, empty = false) {
  const reply = !empty ? Response.json(bodyData) : new Response(new ReadableStream({
    start(controller) {
      controller.enqueue(new TextEncoder().encode(JSON.stringify(bodyData)))
      controller.enqueue(new Uint8Array())
      controller.close()
    },
  }), { headers: { "content-type": "application/json" } })
  const body = reply.body!
  const open = body.getReader.bind(body)
  Object.defineProperty(body, "getReader", { value() {
    const reader = open()
    const release = reader.releaseLock.bind(reader)
    reader.releaseLock = () => {
      release()
      events.push("end")
      stop.abort(new Error("caller left"))
    }
    return reader
  } })
  return reply
}

function options(stop: AbortController, events: string[]) {
  const fetch: typeof globalThis.fetch = async input => {
    const path = new URL(String(input)).pathname
    if (path.endsWith("/usercode")) return Response.json({ device_auth_id: "id", user_code: "user", interval: "1" })
    if (path.endsWith("/deviceauth/token")) return Response.json({ authorization_code: "code", code_verifier: "v" })
    return cancelAtEnd(stop, events)
  }
  return { issuer, clientId, fetch, signal: stop.signal }
}

type Flow = "device" | "browser" | "refresh"
async function authorize(flow: Flow, store: CodexAuthStore, input: ReturnType<typeof options>) {
  if (flow === "refresh") return refreshCodexTokens(store, input)
  if (flow === "device") return runDeviceCodeLogin(store, input)
  const auth = await createBrowserAuthorization({ issuer, clientId })
  return completeBrowserLogin(store, auth, new URLSearchParams({ code: "fixture", state: auth.state }), input)
}

function result(stop: AbortController, action: Promise<unknown>) {
  return action.then(() => "ok", (reason: unknown) => {
    if (reason === stop.signal.reason) return "cancel"
    if (!(reason instanceof Error)) throw reason
    return { name: reason.name, code: Reflect.get(reason, "code") as string, message: reason.message }
  })
}

async function rotated(flow: Flow) {
  const events: string[] = []
  const stop = new AbortController()
  const store = memoryCodexAuthStore(prior)
  const wrapped: CodexAuthStore = { ...store, write(file) { events.push("write"); return store.write(file) } }
  const outcome = await result(stop, authorize(flow, wrapped, options(stop, events)))
  await new Promise<void>(resolve => setImmediate(resolve))
  return { events, outcome, saved: (await store.read())?.tokens?.refresh_token }
}

async function versioned() {
  const events: string[] = []
  const stop = new AbortController()
  const store = memoryCodexCredentialStore(prior)
  const wrapped: CodexCredentialStore = { ...store, commit(input, operation) {
    // This store uses its own lifetime. The revision still belongs to this login.
    events.push("commit", input.expectedRevision === null ? "new" : "compare")
    return store.commit(input, { ...operation, signal: new AbortController().signal })
  } }
  const outcome = await result(stop, refreshCodexTokens(wrapped, options(stop, events)))
  await new Promise<void>(resolve => setImmediate(resolve))
  const record = await store.read({ signal: new AbortController().signal, logger })
  return { events, outcome, saved: record?.value.tokens?.refresh_token }
}

async function copilot(empty = false, pending = false) {
  const events: string[] = []
  const stop = new AbortController()
  const code = { device_code: "test", user_code: "user", verification_uri: "https://github.com/login/device",
    expires_in: 90, interval: 2 }
  let first = true
  const reply = runCopilotDeviceLogin({
    location: "memory", async read() { return undefined },
    async write(file) { events.push("write", file.github?.token ?? "missing") },
  }, { clientId, signal: stop.signal, async fetch() {
    if (!first) {
      const data = pending ? { error: "authorization_pending" } : { access_token: "fake-access", scope: "read:user" }
      return cancelAtEnd(stop, events, data, empty)
    }
    first = false
    return Response.json(code)
  } })
  return { events, outcome: await result(stop, reply) }
}

async function beforeEnd() {
  const events: string[] = []
  const stop = new AbortController()
  const store = memoryCodexAuthStore(prior)
  const wrapped: CodexAuthStore = { ...store, write(file) { events.push("write"); return store.write(file) } }
  let ready = () => {}
  const begun = new Promise<void>(resolve => { ready = resolve })
  const stream = new ReadableStream({
    pull() { ready() }, cancel() { events.push("cancel") },
  }, { highWaterMark: 0 })
  const action = result(stop, refreshCodexTokens(wrapped, {
    ...options(stop, events), fetch: async () => new Response(stream),
  }))
  await begun
  stop.abort(new Error("before end"))
  const outcome = await action
  await new Promise<void>(resolve => setImmediate(resolve))
  return { outcome, saved: (await store.read())?.tokens?.refresh_token, writes: events.includes("write") }
}

async function sample() {
  return { before: await beforeEnd(), device: await rotated("device"), browser: await rotated("browser"),
    refresh: await rotated("refresh"), versioned: await versioned(),
    copilot: await copilot(), trailing: await copilot(true), pending: await copilot(false, true) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("starts the durable write after the last byte even if the caller leaves", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "rotated_grant.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})

it("passes a cancelled refresh signal to a versioned writer that checks it", async () => {
  const stop = new AbortController()
  const store = memoryCodexCredentialStore(prior)
  const writes: boolean[] = []
  const wrapped: CodexCredentialStore = {
    ...store,
    commit(input, operation) {
      writes.push(operation.signal.aborted)
      return store.commit(input, operation)
    },
  }
  await result(stop, refreshCodexTokens(wrapped, options(stop, [])))
  await new Promise<void>(resolve => setImmediate(resolve))
  const saved = await store.read({ signal: new AbortController().signal, logger })
  expect({ writes, saved: saved?.value.tokens?.refresh_token }).toEqual(
    JSON.parse(readFileSync(join(dirname(parity), "versioned_signal.json"), "utf8")),
  )
})

function latch() {
  let resolve!: () => void
  const promise = new Promise<void>(done => { resolve = done })
  return { promise, resolve }
}

async function detachedRotation(hold: boolean) {
  const stop = new AbortController()
  const store = memoryCodexCredentialStore({ ...prior, loginId: hold ? "busy" : "tick" })
  const entered = latch()
  const release = latch()
  const ended = latch()
  const signals: boolean[] = []
  const wrapped: CodexCredentialStore = {
    ...store,
    async commit(input, operation) {
      signals.push(operation.signal.aborted)
      if (signals.length === 1) {
        entered.resolve()
        if (hold) await release.promise
        await new Promise<void>(resolve => setTimeout(resolve, 0))
      }
      try {
        return await store.commit(input, { ...operation, signal: new AbortController().signal })
      } finally {
        if (operation.signal.aborted) ended.resolve()
      }
    },
  }
  await result(stop, refreshCodexTokens(wrapped, options(stop, [])))
  await entered.promise
  let next = "not requested"
  if (hold) {
    const another = new AbortController()
    const deadline = setTimeout(() => another.abort(), 2000)
    try {
      const value = await refreshCodexTokens(wrapped, {
        issuer, clientId, signal: another.signal,
        fetch: async () => Response.json({ ...tokens, refresh_token: "winner" }),
      })
      next = value.refresh_token
    } finally {
      clearTimeout(deadline)
      release.resolve()
    }
  }
  await ended.promise
  const saved = await store.read({ signal: new AbortController().signal, logger })
  return { signals, next, saved: saved?.value.tokens?.refresh_token }
}

it("settles a late writer and releases the cancelled grant queue independently", async () => {
  const report = [await detachedRotation(false), await detachedRotation(true)]
  expect(report).toEqual(JSON.parse(readFileSync(join(dirname(parity), "late_grant.json"), "utf8")))
})

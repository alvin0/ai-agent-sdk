import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage } from "@alvin0/ai-agent-sdk-core"
import { copilotAdapter, memoryCopilotCredentialStore } from "@alvin0/ai-agent-sdk-provider-copilot"
import { frames } from "./upgrade-stream-pipeline-fixture"

function settings() {
  const login = { version: 1 as const, github: { token: "offline", scope: "read:user" }, clientId: "offline" }
  return { authStore: memoryCopilotCredentialStore(login), models: [{ id: "m", name: "M" }] }
}

function overrides(endpoint: unknown) {
  try {
    copilotAdapter({ ...settings(), endpointOverrides: { m: endpoint as never } })
    return "accepted"
  } catch (error) {
    if (!(error instanceof Error)) throw error
    return { code: Reflect.get(error, "code"), message: error.message }
  }
}

async function reply(model: ReturnType<typeof copilotAdapter>) {
  const call = await model.prepareCall("copilot", "m")
  const message = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text: "hi" }] })
  const events = []
  for await (const event of call.stream({ provider: "copilot", model: "m", system: "x", messages: [message] })) {
    events.push(event.type)
  }
  return events
}

async function withCache() {
  let count = 0
  const model = copilotAdapter({ ...settings(), tokenCache: null as never,
    async fetch(input) {
      if (String(input).endsWith("/token")) {
        count++
        return Response.json({ token: "offline-api", expires_at: 2200000000 })
      }
      return new Response(frames("chat").join(""), { headers: { "content-type": "text/event-stream" } })
    },
  })
  return { first: await reply(model), second: await reply(model), count }
}

async function exchange(type: string) {
  const failure = Object.assign(new Error("connect ECONNREFUSED"), { name: "FetchError", type, code: "ECONNREFUSED" })
  try {
    await reply(copilotAdapter({ ...settings(), async fetch() { throw failure } }))
  } catch (error) {
    if (!(error instanceof Error) || !error.cause || typeof error.cause !== "object") throw error
    return { code: Reflect.get(error, "code"), message: error.message, cause: Reflect.get(error.cause, "message"),
      causeType: Reflect.get(error.cause, "type") ?? null, causeCode: Reflect.get(error.cause, "code") ?? null }
  }
  throw Error("expected exchange failure")
}

async function sample() {
  return {
    overrides: [undefined, null, false, "chat-completions", "responses"].map(overrides),
    cache: await withCache(),
    errors: [await exchange("system"), await exchange("network")],
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("validates Copilot endpoints, defaults null caches and preserves exchange cause fields", async () => {
  const expected = readFileSync(join(dirname(parity), "copilot_inputs.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})

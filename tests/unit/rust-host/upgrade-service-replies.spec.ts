import { expect, it } from "vitest"
import { transportJson } from "@alvin0/ai-agent-sdk-provider-http"
import {
  createMessage, createToolResultMessage, createUserMessage, resolveRetryPolicy, ToolCallId,
} from "@alvin0/ai-agent-sdk-core"
import { memoryCodexCredentialStore, codexAdapter } from "@alvin0/ai-agent-sdk-provider-codex"
import { copilotAdapter, memoryCopilotCredentialStore } from "@alvin0/ai-agent-sdk-provider-copilot"
import {
  antigravityAdapter, memoryAntigravityCredentialStore, completeAntigravityLogin, createAntigravityAuthorization,
} from "@alvin0/ai-agent-sdk-provider-antigravity"
import { openAiEmbeddingAdapter } from "@alvin0/ai-agent-sdk-provider-openai"
import { geminiAdapter, geminiEmbeddingAdapter } from "@alvin0/ai-agent-sdk-provider-gemini"
import { openAiDecisionAdapter } from "@alvin0/ai-agent-sdk-provider-openai/decisions"
import { typesafeAdapter } from "@alvin0/ai-agent-sdk-provider-typesafe"
import { booleanQuestion } from "@alvin0/ai-agent-sdk-decision-adapter"

const providerModel = "gpt-6-luna"
const user = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text: "hi" }] })
const unused = JSON.parse("[".repeat(200) + "0" + "]".repeat(200)) as unknown
const issuer = "https://fixture.invalid"

function replies(...data: object[]) {
  return async () => {
    const next = data.shift()
    if (!next) throw new Error("unexpected request")
    return Response.json({ ...next, unused })
  }
}

it("keeps visible Codex models when an extension occurs inside a model or its envelope", async () => {
  const tokens = { id_token: "fake", access_token: "fixture", refresh_token: "offline" }
  const authStore = memoryCodexCredentialStore({ tokens, loginId: "offline" })
  const fetch = replies({ models: [{ slug: providerModel, display_name: "Fixture", visibility: "list", unused }] })
  const adapter = codexAdapter({ authStore, fetch, oauth: { fetch } })
  expect((await adapter.listModels("codex")).map(m => m.id)).toEqual([providerModel])
})

it("keeps the Copilot catalog, including model capabilities", async () => {
  const authStore = memoryCopilotCredentialStore({
    version: 1, github: { token: "offline", scope: "read:user" }, clientId: "offline",
  })
  const row = { id: providerModel, name: "Fixture", capabilities: { type: "chat", unused }, unused }
  const fetch = replies({ token: "fixture", expires_at: 4102444800 }, { data: [row] })
  const adapter = copilotAdapter({ authStore, fetch })
  expect((await adapter.listModels("copilot")).map(m => m.id)).toEqual([providerModel])
})

it("uses the Antigravity token, nested project and account replies", async () => {
  const options = { clientId: "fixture", clientSecret: "offline", authorizationUrl: issuer + "/consent",
    tokenUrl: issuer + "/token", userInfoUrl: issuer + "/account", baseUrl: issuer }
  const redirectUri = "http://localhost:51121/oauth-callback"
  const auth = await createAntigravityAuthorization({ ...options, redirectUri })
  const fetch = replies({ access_token: "first", refresh_token: "fixture", expires_in: 3600 },
    { cloudaicompanionProject: { id: "project", unused } }, { email: "offline@example.test" })
  const params = new URLSearchParams({ state: auth.state, code: "offline" })
  const login = await completeAntigravityLogin(memoryAntigravityCredentialStore(), auth, params, { ...options, fetch })
  expect(login.projectId).toBe("project")
})

it("streams Antigravity parts and usage with extensions on every envelope", async () => {
  const authStore = memoryAntigravityCredentialStore({
    version: 1, projectId: "project", clientId: "offline", obtainedAt: "2026-11-02T00:00:00.000Z",
    tokens: { access_token: "fixture", refresh_token: "offline", expires_at: 2_200_000_000_000 },
  })
  const id = "gemini-account-model"
  const content = { parts: [{ text: "Aé🦋", unused }], unused }
  const candidates = [{ content, finishReason: "STOP", unused }]
  const usageMetadata = { promptTokenCount: 3, candidatesTokenCount: 2, totalTokenCount: 5, unused }
  const data = JSON.stringify({ response: { candidates, usageMetadata, unused }, unused })
  const fetch = async () => new Response("data: " + data + "\n\n", { headers: { "content-type": "text/event-stream" } })
  const call = await antigravityAdapter({ authStore, models: [{ id }], fetch }).prepareCall("antigravity", id)
  const events = []
  for await (const row of call.stream({ provider: "antigravity", model: id, messages: [user] })) events.push(row)
  expect(events.map(e => e.type)).toEqual([
    "usage-progress", "block-start", "text-delta", "block-end", "usage", "finish"])
  expect(events.at(-1)).toMatchObject({ reason: { kind: "stop" } })
})

it.each([true, false])("reads embedding vectors with extensions, Gemini %s", async gemini => {
  const data = [{ index: 0, embedding: [3, 4], unused }]
  const usage = { prompt_tokens: 1, total_tokens: 1, unused }
  const fetch = replies(gemini ? { embeddings: [{ values: [3, 4], unused }] } : { data, usage })
  const adapter = (gemini ? geminiEmbeddingAdapter : openAiEmbeddingAdapter)({ apiKey: "fixture", fetch })
  const items = [{ index: 1, contentParts: [{ type: "text" as const, text: "fixture" }] }]
  const provider = gemini ? "gemini-embedding" : "openai"
  const result = await adapter.embedBatch({ model: providerModel, provider, items, purpose: "retrieval-document",
    dimensions: 2, truncation: "reject" })
  expect(result.vectors).toHaveLength(1)
})

it.each([true, false])("reads decision answers with extensions, OpenAI %s", async openai => {
  const answers = openai ? [{ type: "predicate", name: "yes", probability: 0.95, unused }]
    : { yes: { type: "noul", noul: 0.95, unused } }
  const model = openai ? providerModel : "jev-1.13.0"
  const fetch = replies({ answers, model, usage: { input_tokens: 12, output_tokens: 4, total_tokens: 16, unused } })
  const adapter = (openai ? openAiDecisionAdapter : typesafeAdapter)({ apiKey: "offline", fetch })
  const questions = { yes: booleanQuestion("Yes?", { true: "yes", false: "no" }) }
  const result = await adapter.evaluate({ provider: openai ? "openai" : "typesafe", model, questions, state: {} })
  expect(result).toMatchObject({ model, answers: { yes: { type: "boolean", value: true, probabilityTrue: 0.95 } } })
})

it("replays the full Gemini function-call argument object in the correct slot", async () => {
  const provider = "gemini", model = providerModel
  const raw = JSON.stringify({ key: unused })
  const callId = ToolCallId("a")
  const assistant = createMessage({ role: "assistant", source: { kind: "model", model, provider },
    content: [{ type: "tool-call", name: "f", id: callId, arguments: raw }] })
  const answer = createToolResultMessage({ callId, content: [{ type: "text", text: raw }], isError: false })
  let sent = ""
  const adapter = geminiAdapter({ apiKey: "offline", async fetch(_, init) {
    sent = String(init?.body)
    const data = { event_type: "interaction.completed", interaction: { status: "completed" } }
    return new Response("data: " + JSON.stringify(data) + "\n\n", { headers: { "content-type": "text/event-stream" } })
  } })
  const events = []
  for await (const event of adapter.stream({ provider, model, messages: [user, assistant, answer] })) events.push(event)
  expect(events).toMatchObject([{ type: "finish", reason: { kind: "stop" } }])
  expect(sent).toContain('"arguments":' + raw)
})

it("keeps Antigravity catalog order and reads the entries behind dynamic keys", async () => {
  const authStore = memoryAntigravityCredentialStore({
    version: 1, projectId: "project", clientId: "offline", obtainedAt: "2026-11-02T00:00:00.000Z",
    tokens: { access_token: "fixture", refresh_token: "offline", expires_at: 2_200_000_000_000 },
  })
  const models = { "gemini-z": { displayName: "Last", unused }, "gemini-a": { displayName: "First" } }
  const adapter = antigravityAdapter({ authStore, fetch: replies({ models }) })
  expect((await adapter.listModels("antigravity")).map(m => m.id)).toEqual(["gemini-z", "gemini-a"])
})

it("keeps the entire extended body for a caller decoder", async () => {
  const whole = { id: "custom", unused, data: [{ unused }] }
  const observed = await transportJson({
    connection: {
      baseUrl: issuer, headers: {}, retryPolicy: resolveRetryPolicy(undefined, "fixture"),
      fetch: async () => Response.json(whole),
    },
    path: "/answer", accept: "application/json", body: { value: {}, encoded: "{}", bytes: 2 },
    displayName: "Fixture", provider: "fixture", model: providerModel,
  }, (_session, body) => JSON.stringify(body))
  expect(observed).toBe(JSON.stringify(whole))
})

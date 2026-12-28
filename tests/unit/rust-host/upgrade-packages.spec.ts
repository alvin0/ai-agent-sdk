import { describe, expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, createTextMessage, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent } from "@alvin0/ai-agent-sdk-core/agent"
import { envCredential } from "@alvin0/ai-agent-sdk-auth-node"
import { codexAccountAuthPath } from "@alvin0/ai-agent-sdk-auth-node/codex"
import { copilotAccountAuthPath } from "@alvin0/ai-agent-sdk-auth-node/copilot"
import { antigravityAccountAuthPath } from "@alvin0/ai-agent-sdk-auth-node/antigravity"
import { parseCpuTime, sandboxChildStarted } from "@alvin0/ai-agent-sdk-sandbox-node"
import { anthropicAdapter } from "@alvin0/ai-agent-sdk-provider-anthropic"
import { geminiAdapter } from "@alvin0/ai-agent-sdk-provider-gemini"
import { openAiAdapter } from "@alvin0/ai-agent-sdk-provider-openai"
import { codexAdapter, memoryCodexCredentialStore } from "@alvin0/ai-agent-sdk-provider-codex"
import { copilotAdapter, memoryCopilotCredentialStore } from "@alvin0/ai-agent-sdk-provider-copilot"
import { typesafeAdapter } from "@alvin0/ai-agent-sdk-provider-typesafe"
import {
  antigravityAdapter, memoryAntigravityCredentialStore, createAntigravityAuthorization, completeAntigravityLogin,
} from "@alvin0/ai-agent-sdk-provider-antigravity"
import {
  applyModelContextPolicy, createModelContextPolicy, createHttpProvider, defineWireProtocol, isJsonMediaType,
  parseErrorBody, redactHeaders, requestIdFrom, retryAfterMs,
} from "@alvin0/ai-agent-sdk-provider-http"
import {
  createAgentCardFromDefinition, createDefinedAgentA2AServer, createA2AAgentLink, ServerCallContext,
  A2A_PROTOCOL_VERSION, Role,
} from "@alvin0/ai-agent-sdk-a2a"

const half = "a\ud83d"
const invalid = (value: unknown) => value as never
const signal = new AbortController().signal
const jwt = "e30." + Buffer.from(JSON.stringify({ exp: 4102444800 })).toString("base64url") + ".x"
const tokens = { access_token: jwt, id_token: jwt, account_id: "account", refresh_token: "refresh" }
const copilotStore = () => memoryCopilotCredentialStore({
  version: 1, github: { token: "gho_fake", scope: "read:user" }, clientId: "Iv1.x",
})
const gravityStore = () => memoryAntigravityCredentialStore({
  version: 1, tokens: { access_token: "fake", refresh_token: "refresh", expires_at: Date.now() + 3600000 },
  projectId: "project", clientId: "fake", obtainedAt: new Date().toISOString(),
})

describe("credential and sandbox host values", () => {
  it("keeps the original errors for account names and environment keys", () => {
    expect(() => envCredential(invalid(null))).toThrow("Cannot read properties of null (reading 'trim')")
    for (const path of [codexAccountAuthPath, copilotAccountAuthPath, antigravityAccountAuthPath]) {
      for (const value of [null, undefined]) {
        expect(() => path(invalid(value))).toThrow(`Cannot read properties of ${value} (reading 'includes')`)
      }
      expect(() => path(invalid(1))).toThrow("name.includes is not a function")
      expect(() => path(half)).toThrow(JSON.stringify(half))
    }
  })

  it("omits the user info method for custom fetch", async () => {
    const calls: unknown[] = []
    const options = {
      clientId: "fake", redirectUri: "http://127.0.0.1:1455/callback",
      fetch: async (url: unknown, init?: RequestInit) => {
        if (String(url).includes("userinfo")) {
          calls.push(init?.method)
          return Response.json({ email: "fake@example.invalid" })
        }
        if (String(url).includes("loadCodeAssist")) return Response.json({ cloudaicompanionProject: "project" })
        return Response.json({ ...tokens, expires_in: 3600 })
      },
    }
    const auth = await createAntigravityAuthorization(options)
    const params = new URLSearchParams({ state: auth.state, code: "code" })
    await completeAntigravityLogin(memoryAntigravityCredentialStore(), auth, params, options)
    expect(calls).toEqual([undefined])
  })

  it("handles invalid CPU components and reads the status descriptor on primitive outputs", () => {
    expect(parseCpuTime("NaN")).toBe(0)
    const started = (output: unknown) => sandboxChildStarted(invalid({ statusFd: 3 }), invalid(output))
    for (const value of [1, {}, true]) {
      expect(() => parseCpuTime(invalid(value))).toThrow("value.includes is not a function")
      expect(started(value)).toBeUndefined()
    }
    for (const value of [null, undefined]) {
      expect(() => parseCpuTime(invalid(value))).toThrow(`Cannot read properties of ${value} (reading 'includes')`)
      expect(() => started(value)).toThrow(`Cannot read properties of ${value} (reading '3')`)
    }
  })
})

describe("provider catalogs", () => {
  it("keeps unpaired UTF-16 units in remote model identifiers", async () => {
    const fetch = async (url: unknown) => {
      if (String(url).includes("/token")) return Response.json({ token: "fake", expires_at: 4102444800 })
      return Response.json({ models: [{ slug: half }], data: [{ id: half, capabilities: { type: "chat" } }] })
    }
    const codex = codexAdapter({ fetch, authStore: memoryCodexCredentialStore({ tokens }) })
    const copilot = copilotAdapter({ fetch, authStore: copilotStore() })
    expect(await codex.listModels("codex", signal)).toMatchObject([{ id: half }])
    expect(await copilot.listModels("copilot", signal)).toMatchObject([{ id: half }])
  })

  it("uses the second read of the configured models", async () => {
    for (const provider of ["anthropic", "gemini", "copilot"] as const) {
      let reads = 0
      const options = { apiKey: "fake", get models() { return [{ id: "model-" + ++reads }] } }
      const adapters = { anthropic: () => anthropicAdapter(options), gemini: () => geminiAdapter(options),
        copilot: () => copilotAdapter(Object.assign(options, { authStore: copilotStore() })) }
      const adapter = adapters[provider]()
      expect(await adapter.listModels(provider, signal)).toMatchObject([{ id: "model-2" }])
      expect(reads).toBe(2)
    }
  })

  it("preserves errors for omitted options and non-array catalogs", async () => {
    for (const create of [anthropicAdapter, geminiAdapter]) {
      expect(() => create(invalid(undefined))).toThrow("Cannot read properties of undefined (reading 'displayName')")
    }
    expect(() => openAiAdapter({ apiKey: "fake", models: invalid(1) })).toThrow("models?.some is not a function")
    const adapter = antigravityAdapter({ authStore: gravityStore(), models: invalid(1) })
    await expect(adapter.listModels("antigravity", signal))
      .rejects.toThrow("this.captureConnection(...).models.map is not a function")
  })
})

describe("HTTP bridge", () => {
  it("rejects NaN before falling back to the default window", () => {
    const info = { provider: "p", id: "m", name: "M" }
    const configured = { id: "m", contextWindow: NaN }
    const policy = { defaultContextWindow: 2048 }
    const resolve = createModelContextPolicy({ m: policy }, [configured])
    const error = "contextWindow must be a positive safe integer"
    expect(() => applyModelContextPolicy(info, policy, configured)).toThrow(error)
    expect(() => resolve(info)).toThrow(error)
  })

  it("keeps the error helper coercions and checks request headers in order", () => {
    expect(() => parseErrorBody(invalid(undefined))).toThrow("Cannot read properties of undefined (reading 'slice')")
    for (const value of [Infinity, {}])
      expect(() => parseErrorBody(invalid(value))).toThrow("raw.slice is not a function")
    expect(() => retryAfterMs(invalid(undefined))).toThrow("Cannot read properties of undefined (reading 'trim')")
    for (const value of [0, true, {}]) {
      expect(() => retryAfterMs(invalid(value))).toThrow("value.trim is not a function")
      expect(() => isJsonMediaType(invalid(value))).toThrow("contentType?.split is not a function")
    }
    const keys: string[] = []
    const headers = { get(name: string) { keys.push(name) } }
    expect(() => requestIdFrom(invalid(headers))).toThrow("Cannot read properties of undefined (reading 'length')")
    expect(keys).toEqual(["request-id"])
    expect(redactHeaders({ secret: invalid(undefined) })).toEqual({ secret: "[REDACTED]" })
  })

  it.each(["fetch", "body"])("uses the session deadline for a pending %s", async stage => {
    const protocol = defineWireProtocol({
      id: "custom", defaultDialect: {}, endpointPath: () => "/test", serialize: () => ({}),
      async *translate(events) {
        for await (const event of events) yield { type: "text-delta", index: 0, text: event.data }
        yield { type: "finish", reason: { kind: "stop" } }
      },
    })
    const adapter = createHttpProvider({
      displayName: "Custom", baseUrl: "https://fake.invalid", protocol, auth: { kind: "bearer", token: "fake" },
      requestTimeoutMs: 120, streamIdleTimeoutMs: 20,
      fetch: async () => stage === "fetch" ? new Promise<Response>(() => {}) :
        new Response(new ReadableStream(), { headers: { "content-type": "text/event-stream" } }),
    })
    const consume = async () => {
      for await (const chunk of adapter.stream({ provider: "p", model: "m", messages: [], signal })) {
        throw new Error("Unexpected chunk " + chunk.type)
      }
    }
    await expect(consume()).rejects.toMatchObject({
      message: "Custom request exceeded its 120ms time limit", code: "TIMEOUT",
      cause: { cause: { name: "TimeoutError", code: 23 } },
    })
  })
})

describe("model access during generation", () => {
  it("reads the TypeSafe model separately for validation, serialization and metadata", async () => {
    let reads = 0
    const adapter = typesafeAdapter({
      apiKey: "fake",
      fetch: async (_, init) => {
        expect(reads).toBe(4)
        expect(JSON.parse(String(init?.body)).model).toBe("model-3")
        return Response.json({
          model: "model-4", answers: { q: { type: "noul", noul: 0.95 } }, usage: { input_tokens: 4, output_tokens: 2 },
        })
      },
    })
    await adapter.evaluate({
      provider: "typesafe", get model() { return "model-" + ++reads }, signal,
      questions: { q: { type: "boolean", instructions: "Yes?" } }, state: { text: "hello" },
    })
    expect(reads).toBe(4)
  })

  it("retains the DOM timeout cause for Antigravity streams", async () => {
    const adapter = antigravityAdapter({
      models: [{ id: "m" }], authStore: gravityStore(), requestTimeoutMs: 100,
      fetch: () => new Promise<Response>(() => {}),
    })
    const stream = adapter.stream({
      provider: "antigravity", model: "m", signal, messages: [createTextMessage("hello")],
    })
    const consume = async () => {
      for await (const chunk of stream) throw new Error("Unexpected chunk " + chunk.type)
    }
    await expect(consume()).rejects.toMatchObject({
      code: "TIMEOUT", cause: { code: "TIMEOUT", cause: { name: "TimeoutError", code: 23 } },
    })
  })

  it("reads the Antigravity model again for the response log", async () => {
    let reads = 0
    const logged: string[] = []
    const adapter = antigravityAdapter({
      models: [{ id: "m" }], authStore: gravityStore(),
      responseLogger(record) { logged.push(record.model) },
      fetch: async () => {
        expect(reads).toBe(5)
        const candidates = [{ content: { parts: [{ text: "hello" }] }, finishReason: "STOP" }]
        return new Response("data: " + JSON.stringify({ response: { candidates } }) + "\n\n",
          { headers: { "content-type": "text/event-stream" } })
      },
    })
    const stream = adapter.stream({
      provider: "antigravity", get model() { return ++reads === 6 ? "logged" : "m" },
      signal, messages: [createTextMessage("hello")],
    })
    for await (const chunk of stream) expect(chunk.type).toBeTruthy()
    expect(logged).toEqual(["logged"])
  })
})

describe("A2A publication", () => {
  const agent = defineAgent({ id: "local", provider: "test", model: "m", instructions: "Reply" })
  const options = { url: "http://127.0.0.1:8080/rpc", requireHttps: false }

  it("reads non-enumerable card properties", () => {
    const settings = Object.defineProperty({ ...options }, "tags", { get: () => ["x"] })
    const card = createAgentCardFromDefinition(agent, settings)
    expect(card.skills[0]?.tags).toEqual(["x"])
  })

  it.each([false, true])("publishes working before starting the model, with cancellation %s", async cancel => {
    const order: string[] = []
    class Adapter extends ModelAdapter {
      override async *stream(): AsyncGenerator<StreamChunk> {
        order.push("model")
        yield { type: "text-delta", index: 0, text: "answer" }
        yield { type: "block-end", index: 0, block: { type: "text", text: "answer" } }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
    const registry = new ModelRegistry()
    registry.registerAdapter(["test"], new Adapter())
    const server = createDefinedAgentA2AServer({
      agent, registry, agentCard: createAgentCardFromDefinition(agent, options), sessionOwner: () => "alice",
    })
    const handler = server.requestHandler
    const context = new ServerCallContext({ requestedVersion: A2A_PROTOCOL_VERSION })
    const request = {
      tenant: "", metadata: undefined, message: {
        metadata: undefined, messageId: "input", role: Role.ROLE_USER, taskId: "", contextId: "",
        extensions: [], referenceTaskIds: [],
        parts: [{ metadata: undefined, content: { $case: "text" as const, value: "hello" },
          filename: "", mediaType: "text/plain" }],
      },
      configuration: { taskPushNotificationConfig: undefined, acceptedOutputModes: ["text/plain"],
        returnImmediately: false },
    }
    try {
      for await (const event of handler.sendMessageStream(request, context)) {
        const update = event.payload
        if (update?.$case === "statusUpdate") {
          order.push("status")
          if (cancel) {
            await handler.cancelTask({ id: update.value.taskId, tenant: "", metadata: undefined }, context)
            break
          }
        }
        if (update?.$case === "artifactUpdate") {
          order.push("artifact")
          const artifact = update.value.artifact
          for (const item of [update.value, artifact, artifact?.parts[0]]) {
            expect(item).toHaveProperty("metadata", undefined)
          }
        }
      }
    } finally {
      await server.executor.dispose()
    }
    expect(order).toEqual(cancel ? ["status"] : ["status", "model", "artifact", "status"])
  })

  it("checks the reply shape before accessing its context", async () => {
    const client = { async sendMessage() { return null }, async *sendMessageStream() {} }
    const link = await createA2AAgentLink({ client: invalid(client), agentId: "fake", streaming: false })
    await expect(link.send(invalid({
      teamId: "team", sender: "lead", senderAgentId: "lead", messageId: "mid",
      content: [{ type: "text", text: "work" }], signal,
    }))).rejects.toThrow("Cannot use 'in' operator to search for 'messageId' in null")
  })
})

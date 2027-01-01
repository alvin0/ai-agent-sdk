import { createUserMessage, type GenerateOptions } from "@alvin0/ai-agent-sdk-core"
import { anthropicAdapter } from "@alvin0/ai-agent-sdk-provider-anthropic"
import { geminiAdapter } from "@alvin0/ai-agent-sdk-provider-gemini"
import { openAiAdapter } from "@alvin0/ai-agent-sdk-provider-openai"

export async function read(name: "responses" | "chat" | "anthropic" | "gemini", body: string) {
  const fetch = async () => new Response(body, { headers: { "content-type": "text/event-stream" } })
  const options = { fetch, apiKey: "fixture" }
  const provider = name === "chat" || name === "responses" ? "openai" : name
  const adapter = {
    gemini: geminiAdapter(options), anthropic: anthropicAdapter(options),
    chat: openAiAdapter({ ...options, api: "chat-completions" }), responses: openAiAdapter(options),
  }[name]
  const user = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text: "hello" }] })
  const request = { provider, model: "gpt-6-luna", messages: [user] } as GenerateOptions
  const trace: unknown[] = []
  try {
    for await (const e of adapter.stream(request)) {
      if (e.type === "usage-progress" || e.type === "text-delta") trace.push(e)
      if (e.type === "block-end") trace.push(e.block)
      if (e.type === "finish") trace.push(e.reason.kind)
    }
  } catch (error) {
    trace.push([String(error), error instanceof Error ? Reflect.get(error, "code") : null])
  }
  return { body, trace }
}

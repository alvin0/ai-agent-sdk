import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { direct } from "./upgrade-direct-fixture"
import {
  contentHasDocument, contentHasImage, createMessage, projectDocumentsForTextModel, projectImagesForTextModel,
  textOnlyDocumentText, textOnlyImageText, ToolCallId, type ContentBlock, type DocumentBlock,
  type ImageBlock, type Message,
} from "@alvin0/ai-agent-sdk-core"

const images: ImageBlock[] = [
  { type: "image", source: { kind: "base64", mediaType: "image/png", data: "YQ==" }, detail: "low" },
  { type: "image", source: { kind: "url", url: "https://example.invalid/🙂.gif" } },
  { type: "image", source: { kind: "file", fileId: "" } },
]
const documents: DocumentBlock[] = [
  { type: "document", source: { kind: "base64", mediaType: "application/pdf", data: "Yg==" } },
  { type: "document", source: { kind: "url", url: "https://example.invalid/🙂.pdf" } },
  { type: "document", source: { kind: "file", fileId: "doc" } },
  { type: "document", source: { kind: "file", fileId: "ignored" }, filename: "" },
  { type: "document", source: { kind: "url", url: "x" }, filename: "résumé.pdf", citations: true },
]

function message(content: ContentBlock[]) {
  return createMessage({ role: "user", source: { kind: "user" }, content })
}
function nested(content: ContentBlock[]) {
  return message([{ type: "tool-result", toolCallId: ToolCallId("tool"), isError: true, content: [
    { type: "text", text: "before" },
    { type: "native-tool-call", name: "preview", id: "view", providerState: { opaque: true }, content },
  ] }])
}

function evidence(
  has: typeof contentHasImage, project: typeof projectImagesForTextModel, blocks: ContentBlock[],
) {
  const untouched = message([{ type: "text", text: "nothing" }])
  const messages: Message[] = [untouched, nested(blocks), message([...images, ...documents])]
  const only = [untouched]
  const after = project(messages)
  expect(project(only)).toBe(only)
  expect(after[0]).toBe(untouched)
  expect(Object.isFrozen(after[1])).toBe(true)
  expect(project(after)).toBe(after)
  return { input: messages.map(m => m.content), has: messages.map(m => has(m.content)),
    projected: after.map(m => m.content), remains: after.map(m => has(m.content)) }
}

async function policy(imagePolicy: "strict" | "project", documentPolicy: "strict" | "project") {
  const f = direct("runAgent")
  const name = "lookup", callId = ToolCallId("id")
  const content = [images[0]!, documents[2]!]
  const message = createMessage({ role: "user", source: { kind: "tool", name, callId },
    content: [{ type: "tool-result", toolCallId: callId, content, isError: false }] })
  f.history.append({ kind: "assistant", message: createMessage({
    role: "assistant", source: { kind: "model", provider: "p", model: "gpt-6-luna" },
    content: [{ type: "tool-call", id: callId, name, arguments: "{}" }],
  }) })
  f.history.append({ kind: "tool-call", name, callId, rawArguments: "{}" })
  f.history.append({ kind: "tool-result", callId, message, result: { content, value: 1, isError: false } })
  const result = await f.run({ imagePolicy, documentPolicy,
    config: { provider: "p", model: "test", inputModalities: ["text"] } })
  const reason = result && Reflect.get(result, "reason")
  const block = f.model.requests[0]?.messages.at(-1)?.content[0]
  return {
    calls: f.model.requests.length,
    ...(reason?.failure && { code: reason.failure.code }),
    ...(block?.type === "tool-result" && { content: block.content }),
  }
}

async function sample() {
  return {
    policies: [
      await policy("strict", "project"), await policy("project", "strict"), await policy("project", "project"),
    ],
    image: { ...evidence(contentHasImage, projectImagesForTextModel, images), texts: images.map(textOnlyImageText) },
    document: { ...evidence(contentHasDocument, projectDocumentsForTextModel, documents),
      texts: documents.map(textOnlyDocumentText) },
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("projects inline and nested media without modifying originals or copying unaffected histories", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "message_media.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})

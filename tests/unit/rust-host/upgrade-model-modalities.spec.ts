import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  ModelAdapter, ModelRegistry, type ModelModality, type StreamChunk,
} from "@alvin0/ai-agent-sdk-core"
import { direct, entries } from "./upgrade-direct-fixture"

const file = join(dirname(process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"), "model_modalities.json")

class Media extends ModelAdapter {
  override async resolveModel(provider: string, id: string) {
    const base = { provider, id, name: id }
    if (id === "default") return base
    const output: Record<string, string[]> = {
      extended: ["audio", "text", "video"], empty: [], duplicate: ["text", "text"], invalid: [""],
    }
    return { ...base, inputModalities: ["document", "text"] as ModelModality[],
      outputModalities: output[id] as ModelModality[] }
  }
  override async *stream(): AsyncGenerator<StreamChunk> { yield { type: "finish", reason: { kind: "stop" } } }
}

async function metadata(registry: ModelRegistry, model: string) {
  try {
    const info = await registry.resolveModelInfo("p", model)
    return [info.inputModalities, info.outputModalities === undefined ? "absent" : info.outputModalities]
  } catch (error) {
    if (error instanceof Error && "code" in error) return [error.code, error.message]
    throw error
  }
}

it("preserves extended output modalities independently of requested input", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Media())
  const ids = ["default", "extended", "empty", "duplicate", "invalid"]
  const discovery = await Promise.all(ids.map(id => metadata(registry, id)))
  const requests = await Promise.all(entries.map(async entry => {
    const fixture = direct(entry)
    await fixture.run({ config: { provider: "p", model: "gpt-6-luna", inputModalities: ["image", "text"] } })
    return fixture.model.requests[0]?.inputModalities
  }))
  const expected: unknown = JSON.parse(readFileSync(file, "utf8"))
  expect({ discovery, requests }).toEqual(expected)
})

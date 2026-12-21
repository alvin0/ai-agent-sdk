import { expect, it } from "vitest"
import { configureRuntimeSessionModel, streamRuntimeSession } from "../../../packages/core/src/agent/define/session.ts"
import { defineAgent } from "../../../packages/core/src/agent/define/definition.ts"
import { ModelRegistry } from "../../../packages/core/src/runtime/registry.ts"
import { ModelAdapter } from "../../../packages/core/src/contract/adapter.ts"
import type { GenerateOptions } from "../../../packages/core/src/contract/generate-options.ts"
import type { StreamChunk } from "../../../packages/core/src/stream/chunk.ts"

it("runs the composition stream on the owned session with a one-run instruction overlay", async () => {
  const requests: GenerateOptions[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(input)
      yield { type: "text-delta", index: 0, text: "Checked." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "owned-runtime-stream", provider: "offline", model: "gpt-6-luna",
    instructions: "Check the record.", compaction: false,
  }).createSession({ registry })
  try {
    const handle = streamRuntimeSession(session, "Check.", {}, "Use the audit fields only.")
    for await (const _event of handle) { /* drain */ }
    expect(await handle.result).toMatchObject({ text: "Checked." })
    expect(await handle.toolSourceSnapshots).toEqual([])
    await session.run("Check again.")
    expect(requests).toHaveLength(2)
    expect(requests[0]?.system).toContain("Use the audit fields only.")
    expect(requests[1]?.system).not.toContain("Use the audit fields only.")
    expect(requests[1]?.messages.map(message => message.content[0])).toContainEqual({ type: "text", phase: "final-answer", text: "Checked." })
  } finally {
    await session.close()
  }
})


it("publishes the accepted source revision before the model completes", async () => {
  const registry = new ModelRegistry()
  let active!: () => void
  let finish!: () => void
  const entered = new Promise<void>(resolve => { active = resolve })
  const waiting = new Promise<void>(resolve => { finish = resolve })
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      active()
      await waiting
      yield { type: "text-delta", index: 0, text: "Checked." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "source-revision", provider: "offline", model: "gpt-6-luna",
    instructions: "Check the record.", compaction: false,
  }).createSession({ registry })
  const noop = () => {}
  const logger = { child: () => logger, trace: noop, debug: noop, info: noop, warn: noop, error: noop, fatal: noop }
  const reads: string[] = []
  const references = [{ sourceId: "test-source", revision: "fixture-1" }]
  configureRuntimeSessionModel(session, {
    provider: "offline", model: "gpt-6-luna", logger: () => logger,
    prepareTools: () => ({
      get tools() { reads.push("tools"); return [] },
      get references() { reads.push("references"); return references },
    }),
  })
  const handle = streamRuntimeSession(session, "Check.", {})
  try {
    await Promise.race([entered, handle.result])
    const accepted = await Promise.race([handle.toolSourceSnapshots, Promise.resolve("pending")])
    expect(accepted).toEqual(references)
    expect(reads).toEqual(["tools", "references"])
    expect(Object.isFrozen(accepted)).toBe(true)
    finish()
    expect((await handle.result).report.toolSourceSnapshots).toEqual(references)
  } finally {
    finish()
    await session.close()
  }
})

import { expect, it, vi } from "vitest"
import { executeHost } from "../../../packages/core/src/internal/rust-host/run-host-executor.ts"
import type { Publication, SessionResume, SessionRunPort } from "../../../packages/core/src/internal/rust-host/run-commands.ts"
import { runEffects } from "../../../packages/core/src/internal/rust-host/run-engine-effects.ts"
import { runSpanId, runTraceId } from "../../../packages/core/src/internal/rust-host/run-entropy.ts"
import { ModelRegistry } from "../../../packages/core/src/runtime/registry.ts"

function fixture() {
  const inputs: unknown[] = []
  const effects = runEffects(new ModelRegistry(), {
    provider: "offline", model: "gpt-6-luna", signal: new AbortController().signal,
  }, [], undefined, undefined, {
    runId: runTraceId(), traceId: runTraceId(), parentSpanId: runSpanId(), agentId: "agent", conversationId: "test",
    validateOutput(value) { inputs.push(value) },
  })
  const terminal: Publication = { step: { effects: [] }, turnExit: { kind: "close" } }
  const resume = vi.fn((_input: SessionResume) => terminal)
  const unexpected = (): never => { throw new Error("unexpected start or abort") }
  const session: SessionRunPort = { resume, start: unexpected, abort: unexpected }
  const pending: Publication = { step: { effects: Array.from({ length: 64 }, (_, id) => ({
    kind: "validateOutput", id, text: String(id),
  })) } }
  return { pending, inputs, resume, effects, session, terminal }
}

it("resumes once with the entire ordered synchronous callback batch", async () => {
  const { pending, inputs, resume, effects, session, terminal } = fixture()
  try {
    const done = executeHost({ kind: "delivery", session, effects, pending })
    expect(resume).toHaveBeenCalledTimes(1)
    expect(inputs).toEqual(Array.from({ length: 64 }, (_, id) => id))
    expect(resume.mock.calls[0]![0].replies).toEqual(inputs.map(id => ({ kind: "outputValidated", id, valid: true })))
    expect(await done).toBe(terminal)
  } finally {
    await effects.close()
  }
})

it("does not dispatch the next batch if a stream sink rejects delivery", async () => {
  const { pending, inputs, resume, effects, session } = fixture()
  const failure = new Error("stream closed")
  try {
    await expect(executeHost({
      kind: "delivery", session, effects, pending,
      deliver: () => Promise.reject(failure),
    })).rejects.toBe(failure)
    expect(inputs).toEqual([])
    expect(resume).not.toHaveBeenCalled()
  } finally {
    await effects.close()
  }
})

it("keeps a synchronous publication failure on the session promise without resuming", async () => {
  const { pending, inputs, resume, effects, session } = fixture()
  const cause = new Error("publication failed")
  try {
    const publish = vi.fn(() => { throw cause })
    const result = executeHost({ kind: "session", session, effects, pending, publish })
    expect(publish).toHaveBeenCalledExactlyOnceWith(pending)
    await expect(result).rejects.toBe(cause)
    expect(inputs).toEqual([])
    expect(resume).not.toHaveBeenCalled()
  } finally {
    await effects.close()
  }
})

it("respects a Rust pull boundary even without events and resumes past it for sinks", async () => {
  const { session, effects, resume, terminal } = fixture()
  try {
    const packet: Publication = { step: { effects: [] }, turnPull: true }
    expect(await executeHost({ kind: "delivery", session, effects, pending: packet, pull: true })).toBe(packet)
    expect(resume).not.toHaveBeenCalled()
    expect(await executeHost({ kind: "delivery", session, effects, pending: packet })).toBe(terminal)
    expect(resume).toHaveBeenCalledOnce()
  } finally {
    await effects.close()
  }
})

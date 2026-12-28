import { expect, it } from "vitest"
import { deferred } from "../../../packages/core/src/internal/rust-host/executor.ts"
import { dispatchToolCall } from "../../../packages/core/src/agent/tool/pipeline.ts"
import { deliverChild } from "../../../packages/core/src/internal/rust-host/run-child-delivery.ts"
import { lifecycleInstance } from "../../../packages/core/src/internal/rust-host/run-lifecycle-wave.ts"
import { toolFlow } from "../../../packages/core/src/internal/rust-host/tool-host-contract.ts"

/** What a waiting step of a nested call reads of its program. */
const program = () => ({ execution: new AbortController().signal, shutdown: new AbortController() })

it("captures hook metadata in order without serializing opaque values", () => {
  const trace: string[] = []
  const matcher = { toJSON() { throw new Error("opaque") } }
  const row = {
    get onFailure() { trace.push("failure"); return "stop" },
    get async() { trace.push("async"); return false },
    get matcher() { trace.push("matcher"); return matcher },
    get timeoutMs() { trace.push("timeout"); return 23 },
  }
  const hooks = toolFlow<Parameters<typeof lifecycleInstance>[0]>("registerHooks", [{ PreToolUse: [row], unknown: [row] }])
  expect(trace).toEqual(["failure", "async", "matcher", "timeout"])
  expect(hooks.callbacks[0]).toBe(row)
  expect(JSON.stringify(hooks.metadata)).toBe('[["PreToolUse","stop",false,{},23,null]]')
  const first = lifecycleInstance(hooks), second = lifecycleInstance(hooks)
  const receipt = {} as never
  first.completeBackground(receipt)
  expect(first.drain()?.[0]).toBe(receipt)
  expect(first.drain()).toBeUndefined()
  const signal = first.signal
  first.close()
  expect(signal?.aborted).toBe(true)
  expect(first.signal).toBe(signal)
  first.completeBackground(receipt)
  expect(first.drain()).toBeUndefined()
  expect(second.signal?.aborted).toBe(false)
  second.close()
})

it.each([false, true])("resumes the original child ticket in order (async %s)", async delayed => {
  const trace: string[] = []
  const step = { child: 1, ticket: 2, effect: { kind: "execute", args: 4 } }
  const port = {
    capabilities: { state: program(), execute() {
      trace.push("execute")
      step.ticket++
      return delayed ? Promise.resolve("value") : "value"
    } },
    generation() { trace.push("generation"); return {} },
    binding: { get resumeProgramChild() {
      trace.push("resume")
      return (_id: number, input: string) => {
        expect(JSON.parse(input)).toMatchObject({ child: 1, ticket: 2, completion: { kind: "executed", outcome: "value" } })
        return '{"kind":"completed","result":{"ok":true}}'
      }
    } },
    freezePacket: Object.freeze,
  }
  const result = deliverChild(port, "read", { kind: "step", step })
  expect(trace).toEqual(delayed ? ["execute"] : ["execute", "resume", "generation"])
  await expect(result).resolves.toEqual({ ok: true })
  expect(trace).toEqual(["execute", "resume", "generation"])
})

it("preserves the rejection from an async observation", async () => {
  const failure = {}
  const port = {
    capabilities: {},
    binding: { observeProgramChild() { throw new Error("unexpected resume") } },
    publication: { observation: { dispatch: () => Promise.reject(failure) } },
  }
  await expect(deliverChild(port, "read", { kind: "observe", observations: [] })).rejects.toBe(failure)
})

it.each([undefined, null])("preserves the source of nullish destructuring (%s)", async value => {
  expect(() => toolFlow("registerHooks", [{ PreToolUse: [value] }])).toThrow(
    new TypeError(`Cannot destructure property 'onFailure' of 'row' as it is ${value}.`))
  expect(() => toolFlow("hookTiming", value)).toThrow(
    new TypeError(`Cannot destructure property 'hookTimeoutMs' of 'options' as it is ${value}.`))
  const options = { catalog: new Map(), signal: new AbortController().signal, ...(value === null ? { call: null } : {}) }
  await expect(dispatchToolCall(options as never)).rejects.toMatchObject({
    name: "TypeError", message: `Cannot destructure property 'callId' of 'options.call' as it is ${value}.`,
  })
})

it("captures observation callees before suspension and invokes them on their original receivers after it", async () => {
  const log: string[] = []
  const { promise, resolve } = deferred<never[]>()
  const original = JSON
  const binding = {
    get observeProgramChild() {
      log.push("get observe")
      return function(this: unknown) {
        log.push(this === binding ? "observe" : "wrong binding")
        return '{"kind":"completed","result":{"ok":true}}'
      }
    },
  }
  const json = {
    get parse() {
      log.push("get parse")
      return function(this: unknown, text: string) {
        log.push(this === json ? "parse" : "wrong parser")
        return original.parse(text)
      }
    },
    get stringify() {
      log.push("get stringify")
      return function(this: unknown, value: unknown) {
        log.push(this === json ? "stringify" : "wrong encoder")
        return original.stringify(value)
      }
    },
  }
  const port = {
    binding, capabilities: {}, freezePacket: Object.freeze,
    publication: { observation: { dispatch() { log.push("dispatch"); return promise } }, stamp() { log.push("stamp") } },
  }
  let pending
  try {
    globalThis.JSON = json as unknown as JSON
    pending = deliverChild(port, "read", { kind: "observe", observations: [] })
  } finally { globalThis.JSON = original }
  const reads = ["dispatch", "get parse", "get observe", "get stringify"]
  expect(log).toEqual(reads)
  resolve([])
  await expect(pending).resolves.toEqual({ ok: true })
  expect(log).toEqual([...reads, "stamp", "stringify", "observe", "parse"])
})

it("resumes consecutive asynchronous child steps with their own tickets", async () => {
  const tickets: number[] = []
  const step = (ticket: number) => ({
    kind: "step", step: { child: 4, ticket, effect: { kind: "checkpoint", args: 0, call: {} } },
  })
  const port = {
    capabilities: { state: program(), async checkpoint() {} },
    binding: {
      resumeProgramChild(_: number, request: string) {
        const row = JSON.parse(request)
        tickets.push(row.ticket)
        expect(row).toMatchObject({ child: 4, generation: 6, completion: { kind: "checkpointed" } })
        return JSON.stringify(tickets.length === 1 ? step(12) : { kind: "completed", result: { ok: true } })
      },
    },
    generation: () => ({ generation: 6 }), freezePacket: Object.freeze,
  }
  await expect(deliverChild(port, "read", step(11))).resolves.toEqual({ ok: true })
  expect(tickets).toEqual([11, 12])
})

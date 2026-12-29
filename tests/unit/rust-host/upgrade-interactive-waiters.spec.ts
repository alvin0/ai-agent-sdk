import { expect, it } from "vitest"
import {
  createApprovalBroker, createApprovalRequest, withApprovalPersistence,
} from "../../../packages/core/src/agent/tool/approval.ts"
import { createUserInputBroker, userInputResponseProblem } from "../../../packages/core/src/agent/mode/user-input.ts"
import { ToolCallId } from "../../../packages/core/src/primitives/index.ts"

const callId = ToolCallId("call")
const questions = [{ id: "city", header: "", question: "", options: [], allowFreeForm: true as const }]
const request = { requestId: callId, callId, questions, turn: 1, step: 1, isBlocking: true as const }

it("rejects reuse before reading the abort flag", async () => {
  const broker = createApprovalBroker()
  const approval = createApprovalRequest({ callId, toolName: "f", args: {}, step: 1, turn: 1 })
  expect(await broker.request(approval, AbortSignal.abort())).toBe("abort")
  const signal = new AbortController().signal
  Object.defineProperty(signal, "aborted", { get() { throw new Error("unexpected read") } })
  await expect(broker.request(approval, signal)).rejects.toThrow("approval request must be fresh and SDK-issued")
})

it("journals synchronous approval after the pending write", async () => {
  const broker = createApprovalBroker()
  const log: string[] = []
  broker.onRequest(value => {
    log.push("asked")
    broker.resolve(value.approvalRequestId, "allow")
  })
  const durable = withApprovalPersistence(broker, {
    async savePending() { log.push("start"); await Promise.resolve(); log.push("saved") },
    async saveDecision(_, answer) { log.push(answer) },
  })
  const value = createApprovalRequest({ callId, toolName: "f", args: {}, step: 1, turn: 1 })
  const pending = durable.request(value)
  log.push("returned")
  expect(await pending).toBe("allow")
  expect(log).toEqual(["asked", "start", "returned", "saved", "allow"])
})

it("validates live answers before consuming the waiter, including the three array reads", async () => {
  const broker = createUserInputBroker()
  const pending = broker.request(request)
  expect(broker.resolve(callId, { answers: {} })).toBe(false)
  let count = 0
  const response = { answers: { city: { get answers() { ++count; return ["Hue"] } } } }
  expect(userInputResponseProblem(questions, response)).toBeUndefined()
  expect(count).toBe(3)
  expect(broker.resolve(callId, response)).toBe(true)
  expect(await pending).toEqual({ answers: { city: { answers: ["Hue"] } } })
  expect(broker.pending()).toEqual([])
})

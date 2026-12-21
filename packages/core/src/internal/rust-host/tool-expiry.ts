import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import { executionTeardown, bodyTeardown } from "./run-settlement.ts"

type Body = { pipeline?: true } | undefined

export function expiryReason(milliseconds: number, body: Body) {
  const {kind, message} = toolPolicy<{kind: "Error" | "TimeoutError"; message: string}>("expiryReason",
    { body: body !== undefined, ms: String(milliseconds) })
  return kind === "Error" ? new Error(message) : new DOMException(message, kind)
}

export function teardownFailure(body: Body, ms: number, name: string, reason: Error) {
  return body !== undefined && body.pipeline !== true ? bodyTeardown(ms, reason) : executionTeardown(ms, name, reason)
}

export function raceSettlement<T>(
  first: { kind: "value"; value: T } | { kind: "error"; error: unknown } | undefined,
  expired: () => boolean, timeout: () => Promise<{ kind: "expired" }>,
) {
  if (expired() || first === undefined) return timeout()
  if (first.kind === "error") throw first.error
  return { kind: "settled" as const, value: first.value }
}

export function cleanupTarget(held: Promise<unknown> | undefined, callback: Promise<unknown>) {
  return held ?? callback
}

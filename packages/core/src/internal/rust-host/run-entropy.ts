import type { SpanId, TraceId } from "../../observation/context.ts"
import { UnsupportedRuntimeError } from "../../platform/unsupported-error.ts"

const randomAttempts = 8
const hex = Array.from({ length: 256 }, (_, value) => value.toString(16).padStart(2, "0"))

// Obtain exactly the bytes required by one effect. Each component must be
// nonzero. No entropy is retained across calls or shared between runtimes.
function entropy(length: 8 | 16 | 24 | 64 | 80): string {
  try {
    const random = globalThis.crypto
    const fill = random.getRandomValues
    const bytes = new Uint8Array(length)
    for (let attempt = 0; attempt < randomAttempts; attempt++) {
      fill.call(random, bytes)
      let id = ""
      for (let start = 0; start < length;) {
        let nonzero = 0
        const end = (length === 80 || length === 64) && start >= length - 16 ? start + 8 : Math.min(start + 16, length)
        for (let i = start; i < end; ++i) {
          const byte = bytes[i]!
          nonzero |= byte
          id += hex[byte]
        }
        if (!nonzero) break
        if (end === length) return id
        start = end
      }
    }
  } catch {
    throw new UnsupportedRuntimeError("crypto.getRandomValues")
  }
  throw new UnsupportedRuntimeError("crypto.getRandomValues")
}

export function modelIdentity() {
  const ids = entropy(24)
  return { modelCallId: ids.slice(0, 32) as TraceId, spanId: ids.slice(32) as SpanId }
}

export function turnIdentity() {
  const ids = entropy(64)
  return {
    runId: ids.slice(0, 32) as TraceId, traceId: ids.slice(32, 64) as TraceId,
    spanId: ids.slice(-16) as SpanId,
    firstModel: { modelCallId: ids.slice(64, 96) as TraceId, spanId: ids.slice(96, 112) as SpanId },
  }
}

// A managed member and its initial model call use four disjoint 16-byte
// IDs and two 8-byte spans. No component can be zero or reused on retry.
export function memberIdentity() {
  const ids = entropy(80)
  return {
    runId: ids.slice(0, 32) as TraceId, traceId: ids.slice(32, 64) as TraceId,
    reportTraceId: ids.slice(64, 96) as TraceId, parentSpanId: ids.slice(128, 144) as SpanId,
    firstModel: { modelCallId: ids.slice(96, 128) as TraceId, spanId: ids.slice(144) as SpanId },
  }
}

export function runTraceId(): TraceId {
  return entropy(16) as TraceId
}

export function runSpanId(): SpanId {
  return entropy(8) as SpanId
}

import type { Message } from "../../message/index.ts"

export const sourcePackets = new WeakMap<readonly Message[], string | undefined>()

export function installEncodedRunHistory(adapter: object): void {
  Object.defineProperty(adapter, Symbol.for("@alvin0/ai-agent-sdk/read-encoded-run-history"), {
    value: (messages: readonly Message[]): string | undefined =>
      Object.isFrozen(messages) ? sourcePackets.get(messages) : undefined,
  })
}

// Only arrays decoded from Rust's sanitized summary request enter this map.
// An adapter or middleware that substitutes another array loses the proof.
const summaries = new WeakMap<object, readonly Message[]>()
export const retainSummaryReplay = summaries.set.bind(summaries)
export const summaryReplayFor = summaries.get.bind(summaries)

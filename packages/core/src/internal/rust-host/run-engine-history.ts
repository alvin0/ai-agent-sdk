import { performWire } from "./host-executor.ts"
import type { SessionHistoryPort } from "./run-ports.ts"
import { freezePacket, parseFrozen } from "./freeze-packet.ts"
import type { ImageRetentionSnapshot, ResolvedImageRetentionOptions } from "../../agent/history/image-retention.ts"
import { History } from "../../agent/history/history.ts"
import type { HistorySurfaceNode } from "../../agent/history/project.ts"
import type { HistoryEntry, HistorySnapshot } from "../../agent/history/types.ts"
import type { HistoryHost } from "./history-host.ts"

export type { SessionHistoryPort } from "./run-ports.ts"

type View = { rows: HistoryEntry[]; surface?: number[] }

export function linkedHistory(
  port: SessionHistoryPort,
  detached: () => History | undefined,
  configure: () => History,
  history: History = Object.create(History.prototype) as History,
  initial: readonly HistoryEntry[] = [],
  generationOffset = 0,
  policy?: ResolvedImageRetentionOptions,
): History {
  const published = initial.slice()
  let contiguous = initial.length
  const accept = (rows: readonly HistoryEntry[]) => {
    const result = rows.map(row => published[row.seq - 1] ??= row)
    while (published[contiguous] !== undefined) contiguous++
    return Object.freeze(result)
  }
  const append = {
    accept,
    range(message: string) { throw new RangeError(message) },
    invalid(message: string) { throw new TypeError(message) },
  }
  const view = (surface: boolean) => {
    // Only rows escape. Keep the numeric selection private and skip the
    // JSON reviver's per-field callbacks for these fresh trees.
    const batch = JSON.parse(port.historyView(JSON.stringify({ after: contiguous, surface }))) as View
    accept(freezePacket(batch.rows))
    return batch.surface ?? []
  }
  const surface = (): readonly HistorySurfaceNode[] => {
    const closed = detached()
    if (closed !== undefined) return closed.surface()
    return Object.freeze(view(true).map(seq => {
      const row = published[seq - 1]
      if (row === undefined || !("message" in row.event)) throw new Error("Missing message for history surface row")
      return Object.freeze({ seq, message: row.event.message })
    }))
  }
  const host: HistoryHost = {
    append: (event, surfaceOp) => host.appendBatch([surfaceOp === undefined ? { event } : { event, surfaceOp }])[0]!,
    appendBatch: writes => {
      const closed = detached()
      if (closed !== undefined) return closed.appendBatch(writes)
      return performWire(parseFrozen(port.historyAppend(JSON.stringify(writes))), append)
    },
    entries: () => {
      const closed = detached()
      if (closed !== undefined) return accept(closed.entries())
      view(false)
      return Object.freeze(published.slice())
    },
    messages: () => Object.freeze(surface().map(row => row.message)),
    surface,
    generation: () => detached()?.generation() ?? port.historyGeneration() + generationOffset,
    snapshot: () => detached()?.snapshot() ?? freezePacket(JSON.parse(port.snapshot()) as HistorySnapshot),
    configureImageRetention: input => (detached() ?? configure()).configureImageRetention(input),
    imageRetentionPolicy: () => detached()?.imageRetentionPolicy() ?? policy,
    imageRetentionSnapshot: () => detached()?.imageRetentionSnapshot() ?? (policy === undefined ? undefined
      : parseFrozen<ImageRetentionSnapshot>(port.historyView('{"after":0,"surface":false,"images":true}'))),
    recordImageRetention: metrics => detached()?.recordImageRetention(metrics),
  }
  return Object.assign(history, { host })
}

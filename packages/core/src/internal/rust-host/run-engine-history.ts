import { bindHandleMethods } from "./bind-handle-methods.ts"
import { freezeHistoryPacket, parseFrozen } from "./freeze-packet.ts"
import { History } from "../../agent/history/history.ts"
import type { HistorySurfaceNode } from "../../agent/history/project.ts"
import type { HistoryEntry } from "../../agent/history/types.ts"

type Published = { published: HistoryEntry[]; contiguous: number }

// Each of these visits every row. Keep the loops in JS: a long history would
// otherwise cross into Rust several times for each row.
export const linkedHistoryHost = {
  History, bindHandleMethods, freezePacket: freezeHistoryPacket, parseFrozen,
  accept(state: Published, rows: readonly HistoryEntry[]) {
    const { published } = state
    const result = rows.map(row => published[row.seq - 1] ??= row)
    while (published[state.contiguous] !== undefined) state.contiguous++
    return Object.freeze(result)
  },
  nodes(published: readonly HistoryEntry[], sequences: readonly number[]): readonly HistorySurfaceNode[] {
    return Object.freeze(sequences.map(seq => {
      const event = published[seq - 1]?.event
      if (event === undefined || !("message" in event)) throw new Error("Missing message for history surface row")
      return Object.freeze({ seq, message: event.message })
    }))
  },
  messages: (nodes: readonly HistorySurfaceNode[]) => Object.freeze(nodes.map(node => node.message)),
}

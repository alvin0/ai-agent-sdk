import type { EmbeddingBatchResult, EmbeddingWarning } from '../../embedding/result.ts'
import { captureRows, scan, type Values } from '../../embedding/vector-facts.ts'
import { Channel, type Finish, type Send, words } from './call-packet.ts'

type Usage = EmbeddingBatchResult['usage']
interface Reply {
  values: Values[]
  usage: Usage
  warnings: EmbeddingWarning[]
}

function counter(usage: Usage, name: 'inputTokens' | 'totalTokens') {
  try {
    if (typeof usage !== 'object' || usage === null) return
    const value = usage[name]
    if (value === undefined) return
    return typeof value === 'number' ? value : NaN
  } catch {
    return NaN
  }
}

function evidence(replies: Reply[]) {
  const data = new Float64Array(replies.length * 5)
  let offset = 0
  for (const { usage } of replies) {
    const input = counter(usage, 'inputTokens')
    const total = counter(usage, 'totalTokens')
    data[offset++] = Number(usage !== undefined)
    data[offset++] = Number(input !== undefined)
    data[offset++] = input ?? 0
    data[offset++] = Number(total !== undefined)
    data[offset++] = total ?? 0
  }
  return data
}

export class Results {
  private keys: string[] = []
  private readonly cached: Values[] = []
  private readonly replies: Reply[] = []

  constructor(private readonly port: Channel) {}

  async read(keys: string[]) {
    const { flow, packed, call } = this.port
    const spaces: (string | null)[] = []
    const rows = new Float64Array(keys.length * 4)
    this.keys = keys
    for (let i = 0; i < keys.length; i++) {
      spaces.push(null)
      try {
        const entry = await call.fixed.cache!.store.get(keys[i]!)
        if (typeof entry !== 'object' || entry === null) continue
        const { space, values } = entry
        if (!Array.isArray(values)) continue
        const copy: number[] = []
        rows[i * 4 + 1] = values.length
        rows[i * 4 + 2] = scan(values, copy)
        this.cached[i] = Object.freeze(copy)
        if (typeof space === 'string') spaces[i] = space
      } catch {
        // A failed read supplies no candidate.
      }
    }
    const packet = JSON.stringify({ spaces, cancelled: call.signal.aborted })
    return this.port.receive(flow.read(packet, words(packed, rows)))
  }

  sent(ticket: Send, result: EmbeddingBatchResult) {
    const { flow, packed, call } = this.port
    const vectors = result.vectors
    const usage = result.usage === undefined ? undefined : result.usage
    if (result.providerRequestId !== undefined) void result.providerRequestId
    const warnings = [...result.warnings ?? []]
    const { rows, values } = captureRows(vectors, ticket.indexes, call.dimensions)
    this.replies[ticket.id] = { values, usage, warnings }
    const effect = this.port.receive(flow.sent(ticket.id, words(packed, rows)))
    return { effect, rows }
  }

  async write(id: number, rows: Float64Array) {
    const { call, flow } = this.port
    const { store } = call.fixed.cache!
    let offset = 0
    for (const data of this.replies[id]!.values) {
      const key = this.keys[rows[offset]!]!
      offset += 4
      try {
        await store.set(key, Object.freeze({ space: call.prepared.spaceId, values: Object.freeze([...data]) }))
      } catch {
        // The provider settlement remains authoritative if the cache fails.
      }
    }
    return this.port.receive(flow.written(id))
  }

  collect() {
    const { flow, packed } = this.port
    return this.port.receive(flow.usage(words(packed, evidence(this.replies))))
  }

  finish({ runs, warnings, usage }: Finish) {
    const vectors: Values[] = []
    const notices: EmbeddingWarning[] = []
    for (const [id, start, length] of runs) {
      const source = id === null ? this.cached : this.replies[id]!.values
      for (let i = start; i < start + length; i++) vectors.push(source[i]!)
    }
    for (const notice of warnings) {
      if (typeof notice === 'number') notices.push(...this.replies[notice]!.warnings)
      else {
        if (notice.itemIndexes) Object.freeze(notice.itemIndexes)
        notices.push(Object.freeze(notice))
      }
    }
    if (usage.tokens) Object.freeze(usage.tokens)
    const { profile, spaceId: space } = this.port.call.prepared
    return { vectors, space, profile, usage: Object.freeze(usage), warnings: Object.freeze(notices) }
  }
}

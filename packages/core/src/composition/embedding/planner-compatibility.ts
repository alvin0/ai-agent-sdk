type Batch = {
  items: number
  tokens: number
  bytes: number
}

function emptyBatch(): Batch {
  return { items: 0, tokens: 0, bytes: 0 }
}

export class CompatibleBatchPlanner {
  private current = emptyBatch()
  private closed = emptyBatch()
  private readonly limits: Batch

  constructor(maxItems: number, maxTokens: number, maxBytes: number) {
    this.limits = { items: maxItems, tokens: maxTokens, bytes: maxBytes }
  }

  offer(tokens: number, bytes: number): boolean {
    const { current, limits } = this
    const closes = current.items > 0 && (current.items + 1 > limits.items
      || current.tokens + tokens > limits.tokens || current.bytes + bytes > limits.bytes)
    if (closes) {
      this.closed = current
      this.current = emptyBatch()
    }
    this.current.items += 1
    this.current.tokens += tokens
    this.current.bytes += bytes
    return closes
  }

  totals(closed: boolean): Float64Array {
    const { tokens, bytes } = closed ? this.closed : this.current
    return new Float64Array([tokens, bytes])
  }
}

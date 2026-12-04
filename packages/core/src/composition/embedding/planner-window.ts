import type { EmbeddingBatchCredit, EmbeddingBatchPlanner } from '../../internal/rust-runtime/index.ts'

type CreditPlanner = EmbeddingBatchPlanner & Required<Pick<EmbeddingBatchPlanner, 'offerWithCredit' | 'finishCredit'>>

const safeInteger = Number.isSafeInteger
const FloatTotals = Float64Array

function safeUnsigned(value: number): boolean { return safeInteger(value) && value >= 0 }

function supportsCredit(planner: EmbeddingBatchPlanner): planner is CreditPlanner {
  return planner.offerWithCredit !== undefined && planner.finishCredit !== undefined
}

interface ActivePlanner {
  current: EmbeddingBatchPlanner
}

export function bufferEmbeddingPlanner(
  slot: ActivePlanner, limits: EmbeddingBatchCredit, first: { tokens: number, bytes: number },
): void {
  const planner = slot.current
  if (supportsCredit(planner) && safeUnsigned(first.tokens) && safeUnsigned(first.bytes)
    && safeUnsigned(limits.items) && safeUnsigned(limits.tokens) && safeUnsigned(limits.bytes)) {
    slot.current = new BufferedEmbeddingPlanner(slot, planner, limits)
  }
}

// Only exact additions that fit the capacity granted by Rust stay in the host.
class BufferedEmbeddingPlanner implements EmbeddingBatchPlanner {
  private readonly pending = { items: 0, tokens: 0, bytes: 0 }
  private closed?: Float64Array
  private itemCredit: number
  private tokenCredit: number
  private byteCredit: number

  constructor(
    private readonly slot: ActivePlanner, private readonly planner: CreditPlanner, credit: EmbeddingBatchCredit,
  ) {
    this.itemCredit = credit.items
    this.tokenCredit = credit.tokens
    this.byteCredit = credit.bytes
  }

  offer(tokens: number, bytes: number): boolean {
    const integral = safeUnsigned(tokens) && safeUnsigned(bytes)
    if (integral && this.itemCredit > 0 && tokens <= this.tokenCredit && bytes <= this.byteCredit) {
      this.itemCredit--
      this.tokenCredit -= tokens
      this.byteCredit -= bytes
      this.pending.items++
      this.pending.tokens += tokens
      this.pending.bytes += bytes
      return false
    }
    if (!integral) {
      this.slot.current = this.planner
      if (this.pending.items === 0) return this.planner.offer(tokens, bytes)
      return this.planner.offerWithCredit(this.pending, tokens, bytes)[0] === 1
    }
    const transition = this.planner.offerWithCredit(this.pending, tokens, bytes)
    this.pending.items = this.pending.tokens = this.pending.bytes = 0
    this.itemCredit = transition[3]!
    this.tokenCredit = transition[4]!
    this.byteCredit = transition[5]!
    const closes = transition[0] === 1
    if (closes) {
      this.closed ??= new FloatTotals(2)
      this.closed[0] = transition[1]!
      this.closed[1] = transition[2]!
    }
    return closes
  }

  totals(closed: boolean): Float64Array {
    if (closed) return this.closed ??= new FloatTotals(2)
    const totals = this.planner.finishCredit(this.pending)
    this.pending.items = this.pending.tokens = this.pending.bytes = 0
    return totals
  }
}

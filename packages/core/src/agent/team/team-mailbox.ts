import type { AgentMessageRecord } from './types.ts'
import { deepCloneFreeze } from './common.ts'
import { getPersistentRustRuntime } from '../../internal/rust-runtime/index.ts'
import { releaseOnce } from '../../primitives/release.ts'

const MESSAGE_LIMIT = -1
const BYTE_LIMIT = -2

interface MailboxAccounting {
  reserve(bytes: number): number
  release(bytes: number): void
  accept(bytes: number): void
  clear(): void
}

export function evictsOldest(overflow: unknown): boolean {
  if (overflow !== undefined && overflow !== 'reject' && overflow !== 'evict-oldest') {
    throw new TypeError('mailboxOverflow must be reject or evict-oldest')
  }
  return overflow === 'evict-oldest'
}

/** Reserves capacity before delivery, including outstanding remote replies. */
export class TeamMailbox {
  private readonly records: AgentMessageRecord[] = []
  private readonly budget: MailboxAccounting

  /** With `evict`, the audit log drops its oldest delivered records instead of refusing new messages. */
  constructor(
    private readonly maxMessages: number, private readonly maxBytes: number, evict = false,
  ) {
    const Budget = getPersistentRustRuntime()?.MailboxBudget ?? CompatibilityMailboxBudget
    this.budget = new Budget(maxMessages, maxBytes, evict)
  }

  reserve(contentBytes: number): () => void {
    const evicted = this.budget.reserve(contentBytes)
    if (evicted === MESSAGE_LIMIT) throw new Error(`A2A team reached its ${this.maxMessages}-message mailbox limit`)
    if (evicted === BYTE_LIMIT) throw new Error(`A2A team reached its ${this.maxBytes}-byte mailbox limit`)
    if (evicted > 0) this.records.splice(0, evicted)
    return releaseOnce(() => this.budget.release(contentBytes))
  }

  accept(record: AgentMessageRecord, retainedBytes: number): void {
    this.budget.accept(retainedBytes)
    this.records.push(record)
  }

  messages(): readonly AgentMessageRecord[] { return deepCloneFreeze(this.records) }

  clear(): void {
    this.records.length = 0
    this.budget.clear()
  }
}

/** Compatibility path used when the host has no Rust artifact available. */
class CompatibilityMailboxBudget implements MailboxAccounting {
  private readonly sizes: number[] = []
  private retainedBytes = 0
  private pendingMessages = 0
  private pendingBytes = 0

  constructor(
    private readonly maxMessages: number, private readonly maxBytes: number, private readonly evict: boolean,
  ) {}

  reserve(contentBytes: number): number {
    // Evict only when the message could fit an empty log; a refused message never drains the audit history.
    let evicted = 0
    if (this.evict && this.pendingMessages < this.maxMessages && this.pendingBytes + contentBytes <= this.maxBytes) {
      evicted = this.evictFor(contentBytes)
    }
    const exceeded = this.exceededLimit(contentBytes)
    if (exceeded !== 0) return exceeded
    this.pendingMessages++
    this.pendingBytes += contentBytes
    return evicted
  }

  release(bytes: number): void {
    this.pendingMessages--
    this.pendingBytes -= bytes
  }

  accept(retainedBytes: number): void {
    this.sizes.push(retainedBytes)
    this.retainedBytes += retainedBytes
  }

  clear(): void {
    this.sizes.length = 0
    this.retainedBytes = 0
  }

  private exceededLimit(bytes: number): number {
    if (this.sizes.length + this.pendingMessages >= this.maxMessages) return MESSAGE_LIMIT
    if (this.retainedBytes + this.pendingBytes + bytes > this.maxBytes) return BYTE_LIMIT
    return 0
  }

  private evictFor(bytes: number): number {
    let evicted = 0
    while (this.sizes.length > 0 && this.exceededLimit(bytes) !== 0) {
      this.retainedBytes -= this.sizes.shift()!
      evicted++
    }
    return evicted
  }
}

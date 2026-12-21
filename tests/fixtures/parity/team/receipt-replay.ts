import { createResultClaims } from '../../../../packages/core/src/agent/team/team-result-claims.ts'
import type { AgentMemberOutcome } from '../../../../packages/core/src/agent/team/types.ts'

export interface ReceiptStep {
  op: 'claim' | 'isClaimed' | 'release' | 'forgetRecipient' | 'forgetWorker' | 'clear'
  recipient: string
  worker: string
  id: number
}

export function receiptSchedule(seed: number): ReceiptStep[] {
  let state = seed
  const next = () => (state = (Math.imul(state, 1664525) + 1013904223) >>> 0) >>> 16
  const operations = ['claim', 'claim', 'release', 'isClaimed', 'forgetRecipient', 'forgetWorker', 'clear'] as const
  return Array.from({ length: 48 }, () => ({
    op: operations[next() % operations.length]!,
    recipient: `r${next() % 3}`, worker: `w${next() % 3}`, id: next() % 4,
  }))
}

export function replayReceipts(steps: readonly ReceiptStep[]) {
  const ledger = createResultClaims()
  const outcomes = new Map<number, AgentMemberOutcome>()
  return steps.map(({ op, recipient, worker, id }) => {
    let outcome = outcomes.get(id)
    if (outcome === undefined) {
      outcome = { kind: 'completed', text: String(id) }
      outcomes.set(id, outcome)
    }
    switch (op) {
      case 'clear': ledger.clear(); return null
      case 'forgetRecipient': ledger.forgetRecipient(recipient); return null
      case 'forgetWorker': ledger.forgetWorker(worker); return null
      default: return ledger[op](recipient, worker, outcome)
    }
  })
}

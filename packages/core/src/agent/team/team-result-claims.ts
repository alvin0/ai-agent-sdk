/** Outcome payloads remain with the roster and active collectors. */
import { getPersistentRustRuntime, type TeamResultClaims } from '../../internal/rust-runtime/index.ts'
import type { AgentMemberOutcome } from './types.ts'

interface ResultClaims {
  claim(recipient: string, worker: string, outcome: AgentMemberOutcome): boolean
  isClaimed(recipient: string, worker: string, outcome: AgentMemberOutcome): boolean
  release(recipient: string, worker: string, outcome: AgentMemberOutcome): boolean
  forgetRecipient(name: string): void
  forgetWorker(name: string): void
  clear(): void
}

export function createResultClaims(): ResultClaims {
  const Rust = getPersistentRustRuntime()?.TeamResultClaims
  return Rust === undefined ? new CompatibilityClaims() : new RustResultClaims(new Rust())
}

class RustResultClaims implements ResultClaims {
  // Closing a recipient resets its reads while the same worker's reports can stay archived.
  private readonly recipients = new Map<string, number>()
  private readonly workers = new Map<string, number>()
  private identities = new WeakMap<AgentMemberOutcome, number>()
  private latestName = 0
  private latestOutcome = 0

  constructor(private readonly claims: TeamResultClaims) {}

  claim(recipient: string, worker: string, outcome: AgentMemberOutcome): boolean {
    let id = this.identities.get(outcome)
    if (id === undefined) {
      id = ++this.latestOutcome
      this.identities.set(outcome, id)
    }
    return this.claims.claim(this.nameId(this.recipients, recipient), this.nameId(this.workers, worker), id)
  }

  isClaimed(recipient: string, worker: string, outcome: AgentMemberOutcome): boolean {
    const recipientId = this.recipients.get(recipient)
    const workerId = this.workers.get(worker)
    const id = this.identities.get(outcome)
    return recipientId !== undefined && workerId !== undefined && id !== undefined
      && this.claims.isClaimed(recipientId, workerId, id)
  }

  release(recipient: string, worker: string, outcome: AgentMemberOutcome): boolean {
    const recipientId = this.recipients.get(recipient)
    const workerId = this.workers.get(worker)
    const id = this.identities.get(outcome)
    if (recipientId === undefined || workerId === undefined || id === undefined) return false
    const disposition = this.claims.release(recipientId, workerId, id)
    if (disposition === 2) this.recipients.delete(recipient)
    return disposition !== 0
  }

  forgetRecipient(name: string): void {
    const id = this.recipients.get(name)
    if (id === undefined) return
    this.claims.forgetRecipient(id)
    this.recipients.delete(name)
  }

  forgetWorker(name: string): void {
    const id = this.workers.get(name)
    if (id === undefined) return
    const retired = this.claims.forgetWorker(id)
    this.workers.delete(name)
    if (retired.length === 0) return
    const ids = new Set(retired)
    for (const [recipient, recipientId] of this.recipients) {
      if (ids.has(recipientId)) this.recipients.delete(recipient)
    }
  }

  clear(): void {
    this.claims.clear()
    this.recipients.clear()
    this.workers.clear()
    this.identities = new WeakMap()
    this.latestName = 0
    this.latestOutcome = 0
  }

  private nameId(names: Map<string, number>, name: string): number {
    const known = names.get(name)
    if (known !== undefined) return known
    const id = ++this.latestName
    names.set(name, id)
    return id
  }
}

class CompatibilityClaims implements ResultClaims {
  private readonly delivered = new Map<string, Map<string, AgentMemberOutcome>>()

  claim(recipient: string, worker: string, outcome: AgentMemberOutcome): boolean {
    let claims = this.delivered.get(recipient)
    if (claims === undefined) this.delivered.set(recipient, claims = new Map())
    if (claims.get(worker) === outcome) return false
    claims.set(worker, outcome)
    return true
  }

  isClaimed(recipient: string, worker: string, outcome: AgentMemberOutcome): boolean {
    return this.delivered.get(recipient)?.get(worker) === outcome
  }

  release(recipient: string, worker: string, outcome: AgentMemberOutcome): boolean {
    const claims = this.delivered.get(recipient)
    if (claims?.get(worker) !== outcome) return false
    claims.delete(worker)
    if (claims.size === 0) this.delivered.delete(recipient)
    return true
  }

  forgetRecipient(name: string): void { this.delivered.delete(name) }

  forgetWorker(name: string): void {
    for (const [recipient, claims] of this.delivered) {
      claims.delete(name)
      if (claims.size === 0) this.delivered.delete(recipient)
    }
  }

  clear(): void { this.delivered.clear() }
}

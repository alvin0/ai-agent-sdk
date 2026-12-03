/** Outcome payloads remain with the roster and active collectors. */
import { getPersistentRustRuntime, type TeamResultClaims } from '../../internal/rust-runtime/index.ts'
import { utf16Units } from '../../primitives/utf16.ts'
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

function claimAddress(recipient: string, worker: string): Uint16Array {
  const split = recipient.length
  const address = new Uint16Array(2 + split + worker.length)
  address[0] = split >>> 16
  address[1] = split & 0xffff
  for (let index = 0; index < split; index++) address[2 + index] = recipient.charCodeAt(index)
  for (let index = 0; index < worker.length; index++) address[2 + split + index] = worker.charCodeAt(index)
  return address
}

class RustResultClaims implements ResultClaims {
  private identities = new WeakMap<AgentMemberOutcome, number>()
  private latest = 0

  constructor(private readonly claims: TeamResultClaims) {}

  claim(recipient: string, worker: string, outcome: AgentMemberOutcome): boolean {
    let id = this.identities.get(outcome)
    if (id === undefined) {
      id = ++this.latest
      this.identities.set(outcome, id)
    }
    return this.claims.claim(claimAddress(recipient, worker), id)
  }

  isClaimed(recipient: string, worker: string, outcome: AgentMemberOutcome): boolean {
    const id = this.identities.get(outcome)
    return id !== undefined && this.claims.isClaimed(claimAddress(recipient, worker), id)
  }

  release(recipient: string, worker: string, outcome: AgentMemberOutcome): boolean {
    const id = this.identities.get(outcome)
    return id !== undefined && this.claims.release(claimAddress(recipient, worker), id)
  }

  forgetRecipient(name: string): void { this.claims.forgetRecipient(utf16Units(name)) }
  forgetWorker(name: string): void { this.claims.forgetWorker(utf16Units(name)) }

  clear(): void {
    this.claims.clear()
    this.identities = new WeakMap()
    this.latest = 0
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
    return claims?.get(worker) === outcome && claims.delete(worker)
  }

  forgetRecipient(name: string): void { this.delivered.delete(name) }

  forgetWorker(name: string): void {
    for (const claims of this.delivered.values()) claims.delete(name)
  }

  clear(): void { this.delivered.clear() }
}

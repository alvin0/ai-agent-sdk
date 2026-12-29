import { agentPolicy } from "./agent-policy.ts"

type QueueBinding = { drain: boolean; channel: string }
export type TeamLease = {
  access: "allow" | "lead" | "reject"
  message?: string
  enqueue: { action: "accept" } | { action: "reject"; message: string }
  free: "release" | "ignore"
  lookup: boolean
}
type Bindings = {
  deadline: { name: string; message: string; code: string }
  settleWait: boolean; absentDelivery: object; teamOptions: string[]; managedOptions: string[]
  setupWait: "all" | "any"
  facade: { detached: string }
  missing: Record<"cancel" | "setup" | "redirect" | "admit" | "resume", string>
  active: TeamLease
  lead: number
  redirect: string
  catalog: { block: "text"; emptyResult: null }
  member: QueueBinding; setup: QueueBinding
  firstGeneration: number
}

// The queue contract is constant for this ABI and contains no caller data.
let bindings: Bindings | undefined
export function queueBindings(): Bindings {
  return bindings ??= agentPolicy<Bindings>("teamPortQueues", null)
}

type Receipt<T> =
  | { status: "accepted"; value: T }
  | { status: "rejected"; value: { message: string } }

type Pending<I, O> = {
  input: I
  accept(value: O): void
  reject(error: unknown): void
}

/** Tie an ordered Rust batch to exactly one resolver per host address before
 * disclosing any results. Never accept duplicate or unsolicited receipts. */
export function checkAddresses(
  batch: ReadonlyMap<number, unknown>, rows: readonly [number, unknown][], setup: boolean,
) {
  agentPolicy("teamPortBatch", { expected: [...batch.keys()], received: rows.map(([id]) => id), setup })
}

/** Member publications drain reentrant commands immediately. Setup receipts
 * keep a microtask boundary between the factory and its continuation. */
export function memberQueue<T extends { reject(error: unknown): void }>(
  publish: (batch: Map<number, T>) => void, { drain, channel }: QueueBinding,
) {
  let scheduled = false
  const queue = {
    pending: new Map<number, T>(),
    add(id: number, entry: T) {
      const previous = queue.pending.get(id)
      if (previous) {
        const collision = agentPolicy<{ reject: "previous" | "incoming"; message: string }>(
          "teamPortCollision", { channel, address: id, pending: [...queue.pending.keys()] },
        )
        const error = new Error(collision.message)
        if (collision.reject === "incoming") return entry.reject(error)
        previous.reject(error)
      }
      queue.pending.set(id, entry)
      if (!scheduled) {
        scheduled = true
        queueMicrotask(flush)
      }
    },
  }
  function flush() {
    if (!drain) scheduled = false
    while (queue.pending.size) {
      const batch = queue.pending
      queue.pending = new Map()
      try { publish(batch) }
      catch (error) { for (const entry of batch.values()) entry.reject(error) }
      if (!drain) return
    }
    scheduled = false
  }
  return queue
}

/** Rust reserves unique member addresses before mutating the batch, then maps
 * each input to exactly one receipt (including rejections). */
export function bindSetupReceipts<I extends { member: number }, O>(
  submit: (inputs: I[]) => [number, Receipt<O>][],
): (input: I) => Promise<O> {
  const queue = memberQueue<Pending<I, O>>(batch => {
    const rows = submit(Array.from(batch.values(), entry => entry.input))
    // Bind the entire publication before settling even the first promise.
    // An unresolved or unbound handle goes back to Rust for its verdict.
    const unbound = new Set(batch.keys())
    if (rows.some(([member]) => !unbound.delete(member)) || unbound.size) {
      checkAddresses(batch, rows, true)
    }
    for (const [member, result] of rows) {
      const entry = batch.get(member)!
      if (result.status === "accepted") entry.accept(result.value)
      else entry.reject(new Error(result.value.message))
    }
  }, queueBindings().setup)

  return input => new Promise((accept, reject) => {
    queue.add(input.member, { input, accept, reject })
  })
}

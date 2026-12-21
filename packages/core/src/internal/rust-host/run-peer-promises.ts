import type { SendAgentMessageResult } from "../../agent/team/types.ts"
import { peerScope } from "./run-team-scopes.ts"
import { deferred } from "./executor.ts"
import type { Peer as Capability } from "./run-team-peers.ts"
import type { LinkedStart, PeerEffect } from "./run-team-wire.ts"

type Pending = {
  signal: AbortSignal
  result: ReturnType<typeof deferred<SendAgentMessageResult>>
  started: boolean
  dispose(): void
}

/** Tie live transport callbacks to Rust send IDs. The transport may outlive
 * its cancelled result promise, so retain a separate drain promise. */
export function peerPromises(
  cancelSend: (id: number, peer: number, reason: unknown) => void,
  startDelivery: (effect: PeerEffect) => void,
) {
  const pending = new Map<number, Pending>()

  function retire(member: Capability, retired: number[], reason: Error) {
    for (const id of retired) {
      const work = pending.get(id)
      if (work === undefined) continue
      pending.delete(id)
      work.dispose()
      work.result.reject(reason)
    }
    member.signal.abort(reason)
  }

  function send(capability: Capability, start: LinkedStart, signal?: AbortSignal) {
    const controller = peerScope(capability.signal.signal, signal, start.timeoutMs)
    const result = deferred<SendAgentMessageResult>()
    const cancel = () => cancelSend(start.sendId, start.peer, controller.signal.reason)
    const work: Pending = {
      signal: controller.signal, result, started: false,
      dispose() {
        controller.signal.removeEventListener("abort", cancel)
        controller.dispose()
      },
    }
    pending.set(start.sendId, work)
    if (controller.signal.aborted) cancel()
    else {
      controller.signal.addEventListener("abort", cancel, { once: true })
      if (start.ready !== null) startDelivery(start.ready)
    }
    return result.promise
  }

  function track(capability: Capability, operation: () => Promise<void>, ordered: boolean): void {
    const lifetime = deferred<void>()
    capability.active.add(lifetime.promise)
    if (ordered) capability.tail = lifetime.promise
    const done = () => {
      capability.active.delete(lifetime.promise)
      if (capability.tail === lifetime.promise) delete capability.tail
      lifetime.resolve()
    }
    void operation().then(done, done)
  }

  function dispose() {
    for (const work of pending.values()) work.dispose()
    pending.clear()
  }

  return { pending, retire, send, track, dispose }
}

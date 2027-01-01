import { pinCatalog } from "./run-turn-catalog.ts"
import type { ToolCatalog } from "../../agent/tool/registry.ts"
import { deferred } from "./executor.ts"
import { decodeRunPublication } from "./run-engine-history-packet.ts"
import { inlineReceipt } from "./run-session-receipts.ts"
import { turnChannel } from "./run-channels.ts"
import { toolRevision } from "./tool-identities.ts"

/** Report registry edits on the existing completion packet. Each iterator has its own pin. */
function delivery() {
  let pending: ReturnType<typeof deferred<void>> | undefined
  let timer: ReturnType<typeof setTimeout> | undefined
  function release() {
    if (timer !== undefined) clearTimeout(timer)
    timer = undefined
    pending?.resolve()
    pending = undefined
  }
  return {
    receive(packet: { notification?: string; events?: unknown }) {
      if (pending && packet.notification === "announce") {
        // Let the iterator finish the handoff before another synchronous callback.
        Object.assign(packet, { announced: pending.promise.then(() => Promise.resolve()) })
        release()
      } else if (pending && packet.events) release()
      if (packet.notification === "offer") {
        pending = deferred<void>()
        Object.assign(packet, { releaseEvent: release })
      }
    },
    wait() {
      if (!pending) return undefined
      // A hook can itself be waiting for this event.
      timer = setTimeout(release, 0)
      return pending.promise
    },
  }
}

// An unaccounted channel only needs the terminal input release.
function unpack(owner: { releaseInput?: () => void }, apply: () => string) {
  const packet = decodeRunPublication(apply())
  if (packet.turnExit || packet.failure || packet.admissionFailure) owner.releaseInput?.()
  return packet
}

export function turnCatalog() {
  const slot = delivery()
  let changed: (() => boolean) | undefined
  return {
    wait: slot.wait,
    pinTurnCatalog(source: ToolCatalog | undefined) {
      const pin = pinCatalog(source)
      if (!source) return pin
      let revision = toolRevision(source)
      if (revision !== undefined) changed = () => {
        const current = toolRevision(source)
        if (revision === current) return false
        revision = current
        return true
      }
      return pin
    },
    turnChannel(engine: Parameters<typeof turnChannel>[0], start: Parameters<typeof turnChannel>[1],
      receive: Parameters<typeof turnChannel>[2] | { releaseInput?: () => void }) {
      function publish(apply: () => string) {
        const packet = typeof receive === "function" ? receive(apply) : unpack(receive, apply)
        slot.receive(packet as { notification?: string })
        return packet
      }
      const port = turnChannel(engine, start, publish)
      const resume = port.resume
      const edited = changed
      port.resume = input => {
        if (edited?.()) {
          const changed = { ...input, registryChanged: true }
          return resume(changed)
        }
        const reply = inlineReceipt(input)
        return reply ? publish(() => engine.resumeTurn(0, reply.id, reply.data)) : resume(input)
      }
      return port
    },
  }
}

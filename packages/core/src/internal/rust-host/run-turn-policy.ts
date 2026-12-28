import { inputHost } from "./run-model-input.ts"
import { ToolRegistry } from "../../agent/tool/registry.ts"
import { captured } from "../../agent/tool/callback-binding.ts"
import { registryTable } from "./run-catalog-capabilities.ts"
import { deferred } from "./executor.ts"
import { decodeRunPublication } from "./run-engine-history-packet.ts"
import { turnChannel } from "./run-channels.ts"
import { catalogIdentities, toolRevision } from "./tool-identities.ts"

import { effectReceipt } from "./run-effect-binding.ts"

// Preserve the original prototype identities across later user overrides.
const { names, schemas, executionMode } = ToolRegistry.prototype
export const catalogPorts = {
  names, schemas, executionMode, ToolRegistry, captured, registryTable,
  catalogIdentities, inputHost,
}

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
    pinTurnCatalog(source: object) {
      const pin = effectReceipt("pinTurn", { source, host: catalogPorts })
      const revision = toolRevision(source)
      if (pin && revision !== undefined) changed = () => toolRevision(source) !== revision
      return pin
    },
    turnChannel(engine: Parameters<typeof turnChannel>[0], start: Parameters<typeof turnChannel>[1],
      receive: Parameters<typeof turnChannel>[2] | { releaseInput?: () => void }) {
      const port = turnChannel(engine, start, apply => {
        const packet = typeof receive === "function" ? receive(apply) : unpack(receive, apply)
        slot.receive(packet as { notification?: string })
        return packet
      })
      const resume = port.resume
      const edited = changed
      if (edited) port.resume = input => {
        const receipt = edited() ? { ...input, registryChanged: true } : input
        return resume(receipt)
      }
      return port
    },
  }
}

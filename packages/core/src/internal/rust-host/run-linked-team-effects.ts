import { finishPeerWake, finishPeerSend } from "./run-team-ports.ts"
import { peerPromises } from "./run-peer-promises.ts"
import { agentPolicy } from "./agent-policy.ts"
import { teamError, type TeamFault } from "./run-team-error.ts"
import { waitForHost } from "./run-host-executor.ts"
import { peerBindings, type Peer as Capability, detachedPeer as abortMessage } from "./run-team-peers.ts"
import { sentMessage } from "./run-request.ts"
import type { LinkedTeamEngine } from "./run-ports.ts"
import type { AgentTeamEvent, SendAgentMessageResult } from "../../agent/team/types.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { messageOf } from "../../errors/thrown-value.ts"

import type { Wake, PeerEffect, LinkedStart, PeerReceipt } from "./run-team-wire.ts"
export type { LinkedStart } from "./run-team-wire.ts"
export type { LinkedTeamEngine } from "./run-ports.ts"
type PeerRoute = { track: boolean } & ({ port: "transport" | "inject" } | { message: string })

/** Retain the user transport and only the cancellation and output handles for its sends. */
export function linkedTeamEffects(
  engine: LinkedTeamEngine, publish: (event: AgentTeamEvent) => void,
  settings: { teamId: string; disposeTimeoutMs?: number | undefined },
) {
  const promises = peerPromises((id, peer, cause) => settle(id, peer, { kind: "cancelled", error: messageOf(cause) }, cause), startDelivery)
  const { pending, track } = promises
  let closing = false
  const { links, capabilities, linkAgent, attach, detach } = peerBindings(engine, publish, retire, () => closing)

  function retire(member: Capability, retired: number[]) {
    promises.retire(member, retired, abortMessage())
  }

  function lookup(peer: Capability | undefined): Capability {
    agentPolicy("teamPortPeerLookup", [false, peer?.kind])
    return peer!
  }

  function send(start: LinkedStart, signal?: AbortSignal): Promise<SendAgentMessageResult> {
    const capability = lookup(links.get(start.peer))
    return promises.send(capability, start, signal)
  }

  function startDelivery(effect: PeerEffect): void {
    const capability = links.get(effect.peer)
    const work = pending.get(effect.id)
    const previous = capability?.tail
    const route = agentPolicy<"retired" | "wait" | PeerRoute>("teamPortPeerStart", {
      effect: effect.kind,
      pending: work !== undefined, capability: capability?.kind, draining: previous !== undefined,
    })
    switch (route) {
      case "retired": return
      case "wait":
        void waitForHost(previous!, work!.signal).then(() => startDelivery(effect), () => undefined)
        return
      default: return track(capability!, () => perform(effect, route, capability!, work!), route.track)
    }
  }

  function startWake(wake: Wake): void {
    const capability = links.get(wake.peer)
    if (agentPolicy<string>("teamPortPeerLookup", [true, capability?.kind]) === "wake") {
      track(capability!, () => performWake(wake, capability as Extract<Capability, { kind: "attached" }>), false)
    }
  }

  async function perform(
    effect: PeerEffect, route: PeerRoute, capability: Capability,
    work: NonNullable<ReturnType<typeof pending.get>>,
  ): Promise<void> {
    const signal = work.signal
    try {
      signal.throwIfAborted()
      if ("message" in route) throw new Error(route.message)
      if (route.port === "inject") {
        const target = capability as Extract<Capability, { kind: "attached" }>
        target.session.inject(deepFreeze((effect as Extract<PeerEffect, { kind: "attached" }>).message))
        settle(effect.id, effect.peer, { kind: "injected" })
        return
      }
      const remote = capability as Extract<Capability, { kind: "linked" }>
      work.started = true
      publish({ type: "member-run-start", member: capability.name })
      signal.throwIfAborted()
      const result = await remote.send({ ...(effect as Extract<PeerEffect, { kind: "linked" }>).input, signal })
      settle(effect.id, effect.peer, { kind: "returned", result })
    } catch (cause) {
      settle(effect.id, effect.peer, { kind: "threw", error: messageOf(cause) }, cause)
    }
  }

  function settle(id: number, peer: number, receipt: PeerReceipt & { error?: string }, cause?: unknown): void {
    const work = pending.get(id)
    const capability = links.get(peer)
    // Retirement removes and rejects the resolver before aborting its signal.
    // A late completion has no resolver. A surviving resolver must always settle.
    if (work === undefined) return
    pending.delete(id)
    work.dispose()
    try {
      const live = lookup(capability)
      const publication = finishPeerSend(engine, id, peer, receipt, work.started)
      if (publication === null) return work.result.reject(cause)
      const member = live.name
      const { event, error, wake, ready } = publication
      if (event === "member-run-end") publish({ type: event, member })
      if (event === "member-run-error") publish({ type: event, member, error: error! })
      switch (publication.completion) {
        case "accept": {
          const message = deepFreeze(publication.accepted!)
          publish({ type: "message-accepted", message })
          work.result.resolve(deepFreeze(sentMessage(message)))
          break
        }
        case "rejectCause": work.result.reject(cause); break
        case "rejectResult": work.result.reject(new Error(error!)); break
      }
      // Both capabilities were published together. A wake failure cannot
      // strand the next delivery after Rust has dequeued it.
      try {
        if (wake) startWake(wake)
      } finally {
        if (ready) startDelivery(ready)
      }
    } catch (error) {
      work.result.reject(agentPolicy<string>("teamPortPeerFailure", receipt.kind) === "cause" ? cause : error)
    }
  }

  async function performWake(wake: Wake, target: Extract<Capability, { kind: "attached" }>): Promise<void> {
    const signal = target.signal.signal
    let started = false
    try {
      await target.session.whenIdle(signal)
      signal.throwIfAborted()
      if (agentPolicy<string>("teamPortPeerInput", target.session.hasUnansweredInput?.()) === "run") {
        started = true
        publish({ type: "member-run-start", member: target.name })
        const response = await target.session.runPending({ signal })
        publish({ type: "member-run-end", member: target.name, response })
      }
    } catch (error) {
      const type = agentPolicy<"member-run-cancelled" | "member-run-error" | null>(
        "teamPortPeerEvent", [started, signal.aborted],
      )
      if (type === "member-run-cancelled") publish({ type, member: target.name })
      if (type === "member-run-error") publish({ type, member: target.name, error: messageOf(error) })
    } finally {
      // The observer can detach a session synchronously.
      if (agentPolicy<boolean>("teamPortPeerWake", [closing, links.get(wake.peer) === target])) {
        const next = finishPeerWake(engine, wake)
        if (next !== null) startWake(next)
      }
    }
  }

  async function whenIdle(name: string, signal?: AbortSignal): Promise<void> {
    signal?.throwIfAborted()
    const member = lookup(capabilities.get(name))
    for (;;) {
      const session = member.kind === "attached" ? member.session : undefined
      switch (agentPolicy<string>("teamPortPeerIdle", [member.active.size > 0, Boolean(session?.isRunning)])) {
        case "deliveries": await waitForHost(Promise.all(member.active), signal); break
        case "idle": await session!.whenIdle(signal); break
        case "done": return
      }
    }
  }

  function cancellation(member: Capability, reason: unknown): Promise<void> {
    const previous = member.signal
    member.signal = new AbortController()
    previous.abort(reason)
    return boundedHostWait(member.active, member.name, true)
  }

  function dispose(reason: unknown): Promise<void> {
    closing = true
    const active = new Set<Promise<void>>()
    for (const capability of links.values()) {
      for (const work of capability.active) active.add(work)
      capability.signal.abort(reason)
    }
    promises.dispose()
    links.clear()
    capabilities.clear()
    return boundedHostWait(active, settings.teamId, false)
  }

  return {
    linkAgent, attach, detach, send, dispose, whenIdle,
    has: (name: string) => capabilities.has(name),
    activity(): string | undefined {
      return JSON.stringify([...capabilities.values()].map(peer => ({
        id: peer.id, running: ("session" in peer ? peer.session : undefined)?.isRunning,
      })))
    },
    cancel(name: string, reason: unknown) {
      const member = lookup(capabilities.get(name))
      return cancellation(member, reason)
    },
  }
  async function boundedHostWait(active: Set<Promise<void>>, name: string, member: boolean): Promise<void> {
    if (active.size === 0) return
    const { timeout, error } = agentPolicy<{ timeout: number; error: TeamFault }>(
      "teamPortPeerDrain", { name, member, timeoutMs: settings.disposeTimeoutMs },
    )
    await waitForHost(Promise.all(active), undefined, timeout, teamError(error))
  }
}

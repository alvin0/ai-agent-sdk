import { agentPolicy } from "./agent-policy.ts"
import type { LinkAgentOptions, AgentTeamMember, AgentTeamEvent } from '../../agent/team/types.ts'
import type { TeamSessionPort, TeamMemberAttachmentOptions } from '../../agent/team/contracts.ts'
import type { LinkedTeamEngine } from './run-ports.ts'
import { queueBindings } from "./run-team-setup-batch.ts"
import { peerMetadata } from './run-request.ts'
import { deepFreeze } from '../../primitives/index.ts'
export const detachedPeer = () => new Error(queueBindings().facade.detached)
export type Peer = { id: number; name: string; signal: AbortController; active: Set<Promise<void>>;
  tail?: Promise<void> } & (
  | { kind: 'linked'; send: LinkAgentOptions['transport']['send'] }
  | { kind: 'attached'; session: TeamSessionPort }
)
export function peerBindings(engine: LinkedTeamEngine, publish: (event: AgentTeamEvent) => void,
  retire: (peer: Peer, ids: number[]) => void, closing: () => boolean) {
  const links = new Map<number, Peer>()
  const capabilities = new Map<string, Peer>()
  function release(peer: Peer, running: boolean) {
    const cancelled = JSON.parse(engine.unlinkPeer(peer.id, running)) as number[]
    links.delete(peer.id)
    capabilities.delete(peer.name)
    retire(peer, cancelled)
  }
  function linkAgent(options: LinkAgentOptions, previous = false) {
    const name = options.name
    const { transport, description } = options
    const send = transport?.send
    agentPolicy("teamPortFacadePeer", { operation: "link", name, closing: closing(), send: typeof send === "function" })
    const bound = send.bind(transport)
    const [id, member] = JSON.parse(
      engine.linkPeer(JSON.stringify({ metadata: { name, agentId: transport.agentId, description,
        previous, attachedAt: new Date().toISOString() },
        transport: { protocol: transport.protocol } }))) as [number, AgentTeamMember]
    const peer: Peer = { kind: 'linked', id, name, send: bound, signal: new AbortController(), active: new Set() }
    links.set(id, peer)
    capabilities.set(name, peer)
    publish({ type: 'member-linked', member: deepFreeze(member) })
    return () => {
      if (links.get(id) !== peer) return
      agentPolicy("teamPortFacadePeer", { operation: "unlink", name, pending: peer.active.size })
      release(peer, false)
    }
  }
  function attach(session: TeamSessionPort, inputOptions?: TeamMemberAttachmentOptions) {
    const options = { ...inputOptions }
    const { name, lead, tools } = agentPolicy<{ name: string; lead: boolean; tools: string }>("teamPortFacadePeer", {
      operation: "attach", closing: closing(), name: options?.name, id: session.definition.id,
      role: options?.role, tools: options?.tools,
    })
    const input = { conversationId: session.conversationId, instructions: options?.instructions, lead,
      running: session.isRunning, tools }
    const metadata = { ...peerMetadata(name, session, options), attachedAt: new Date().toISOString() }
    const [id, member] = JSON.parse(
      engine.attachPeer(JSON.stringify({ metadata, session: input }))) as [number, AgentTeamMember]
    const peer: Peer = { kind: 'attached', id, name, session, signal: new AbortController(), active: new Set() }
    links.set(id, peer)
    capabilities.set(name, peer)
    publish({ type: 'member-attached', member: deepFreeze(member) })
  }
  function detach(name: string) {
    const peer = capabilities.get(name)
    if (!agentPolicy<boolean>("teamPortFacadePeer", { operation: "detach", kind: peer?.kind })) return false
    const target = peer as Extract<Peer, { kind: "attached" }>
    release(target, target.session.isRunning)
    return true
  }
  return { links, capabilities, linkAgent, attach, detach }
}

import { deferred } from "./executor.ts"
import { peerScope } from "./run-team-scopes.ts"
import { agentPolicy } from "./agent-policy.ts"
export const peerHost = () => ({
  deferred, peerScope, agentPolicy: (op: string, input: unknown) => agentPolicy(op, input),
  input: (input: object, signal: AbortSignal) => ({ ...input, signal }),
  dropTail(peer: { tail?: unknown }) { delete peer.tail },
  ignore() {},
})

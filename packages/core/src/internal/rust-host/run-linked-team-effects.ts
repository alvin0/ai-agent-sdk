import { runStamp } from "./run-engine-model.ts"
import { finishPeerWake, finishPeerSend } from "./run-team-ports.ts"
import { peerHost } from "./run-peer-promises.ts"
import { teamError } from "./run-team-error.ts"
import { waitForHost } from "./run-host-executor.ts"
import { peerBindings, detachedPeer } from "./run-team-peers.ts"
import { sentMessage } from "./run-request.ts"
import type { LinkedTeamEngine } from "./run-ports.ts"
import type { AgentTeamEvent, SendAgentMessageResult } from "../../agent/team/types.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { messageOf } from "../../errors/thrown-value.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import type { LinkedStart } from "./run-team-wire.ts"
export type { LinkedStart, LinkedTeamEngine }

import { callbackHost } from "./run-managed-team.ts"
import { workerCallScope } from "./run-team-scopes.ts"
let callbacks: ReturnType<typeof callbackHost> | undefined

export function linkedTeamEffects(engine: LinkedTeamEngine, publish: (event: AgentTeamEvent) => void,
  settings: { teamId: string; disposeTimeoutMs?: number | undefined }) {
  const host = { ...(callbacks ??= callbackHost()), ...peerHost(), peerBindings, detachedPeer, finishPeerWake,
    finishPeerSend, runStamp, workerCallScope, teamError, waitForHost, sentMessage, deepFreeze, messageOf }
  return requireRustRuntime().coreJsGlue("sessionSetup", ["peers", host, engine, publish, settings]) as
    Pick<ReturnType<typeof peerBindings>, "linkAgent" | "attach" | "detach"> & {
      send(start: LinkedStart, signal?: AbortSignal): Promise<SendAgentMessageResult>
      whenIdle(name: string, signal?: AbortSignal): Promise<void>
    }
}

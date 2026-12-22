import { flow } from "./run-engine-session.ts"
import type { AgentSession } from "../../agent/define/session.ts"
import type { ManagedAgentTeamOptions } from "../../agent/team/managed-types.ts"
import type { WorkerObservation } from "./run-worker-observation.ts"
import type { ConfiguredWorker } from "./run-worker-setup.ts"
import type { MemberEffectTransport } from "./run-team-sessions.ts"

export function driveManagedMember(
  lead: AgentSession, prepared: ConfiguredWorker, transport: MemberEffectTransport,
  parent: AbortSignal, observer: WorkerObservation,
  sessionTools: ReturnType<typeof import("./run-team-grants.ts").controlGrants>["sessionTools"],
  onEvent?: ManagedAgentTeamOptions["onWorkerEvent"],
): Promise<void> {
  return flow("member", lead, prepared, transport, parent, observer, sessionTools, onEvent)
}

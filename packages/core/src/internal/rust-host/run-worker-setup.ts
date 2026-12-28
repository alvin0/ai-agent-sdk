import { NOOP_OBSERVATION_PORT } from "../../observation/index.ts"
import { driveFacts } from "./run-team-capture.ts"
import { launchFactory } from "./run-worker-factory.ts"
import { cloneAgent } from "../../agent/define/definition.ts"
import { AgentSession } from "../../agent/define/session.ts"
import { workerSetupScope } from "./run-team-scopes.ts"
import type { runStamp } from "./run-engine-effects.ts"
import { constructingWorkers, sessionDiagnostics, hostError } from "./session-bindings.ts"
import { captureWorkerSession, states } from "./run-engine-session.ts"

export interface WorkerSetupEngine {
  beginWorkerSetup(member: number, stamp: ReturnType<typeof runStamp>, source: WorkerSetupRequest["select"]["key"],
    lead: string, worker?: string): Promise<WorkerSetupRequest>
  finishWorkerSetup(receipt: SetupCompletion): Promise<WorkerSetupResult>
}

import type { WorkerSetupRequest, SetupCompletion, WorkerSetupResult } from "./run-team-wire.ts"
export type { WorkerSetupRequest, SetupCompletion, ToolScope, WorkerSetupResult } from "./run-team-wire.ts"

type WorkerCapabilities = {
  agent: AgentSession
  catalog: Pick<ReturnType<typeof captureWorkerSession>, "lifecycle" | "tools">
}

export type ConfiguredWorker = WorkerCapabilities & Extract<WorkerSetupResult, { kind: "ready" }>

export function workerSetupHost() {
  return {
    AgentSession, cloneAgent, constructingWorkers, workerSetupScope, captureWorkerSession, NOOP_OBSERVATION_PORT,
    states, sessionDiagnostics, hostError, driveFacts,
    startFactory(factory: Function, receiver: unknown, request: unknown, signal: AbortSignal) {
      return launchFactory(() => Reflect.apply(factory, receiver, [request]), signal)
    },
    copyLayers: (...layers: object[]) => layers.reduce((out, layer) => ({ ...out, ...layer }), {}),
  }
}

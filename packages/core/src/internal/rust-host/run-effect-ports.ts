import { toolHandles, programHandles } from "./run-tool-handles.ts"
import { effectCapabilities } from "./run-effect-capabilities.ts"
import type { EffectLease } from "./run-leases.ts"
import type { RunCapabilities } from "./run-capabilities.ts"
import { createApprovalRequest } from "../../agent/tool/approval.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { releaseRun, settleTools } from "./run-effect-lifetime.ts"
import { settlesNow, settlesWithin } from "./run-host-wait.ts"
import { stageTeardown } from "./run-settlement.ts"
import { runAround } from "./run-tool-around.ts"
import { performLifecycleWave } from "./run-lifecycle-wave.ts"
import { runObservationEffects } from "./run-observation-effects.ts"
import { toolFaultSink } from "./run-engine-tools.ts"
import { runWorkClock } from "./run-work-clock.ts"
import { toolPolicyPort } from "./run-tool-policy.ts"
import { modelPorts, type ModelOptions } from "./run-engine-model.ts"

export type EffectOptions = ModelOptions<RunCapabilities>

type Leases = ReturnType<typeof toolHandles>
type Capabilities = typeof effectCapabilities
interface OpenRun extends EffectLease, Pick<Parameters<typeof toolHandles>[0], "fault" | "teardown" | "logContext"> {
  errors: unknown[]
  leases: Leases
  capabilities: ReturnType<Capabilities>
  issueCapability: ReturnType<Capabilities>["perform"]
}

/** Open the tool handles and the capabilities of a run in one step. The entries are those of Rust. */
function openTools(run: OpenRun, programs: boolean, retire: (leases: Leases, slot: number) => void,
  forget: (leases: Leases, slot: number, head?: unknown) => void, issue: Parameters<Capabilities>[1]) {
  run.fault = toolFaultSink(run.errors)
  const leases = run.leases = toolHandles(run, programs ? programHandles : undefined)
  run.timers = leases.timers
  run.retireTimer = leases.retireTimer = slot => retire(leases, slot)
  run.forget = leases.forget = (slot: number, head?: unknown) => forget(leases, slot, head)
  run.capabilities = effectCapabilities(run, issue)
  run.issueCapability = run.capabilities.perform
}

export function effectPorts() {
  return { ...modelPorts(), openTools, settlesNow,
    settlesWithin, stageTeardown, createApprovalRequest, releaseRun, runAbortScope, settleTools,
    runAround, performLifecycleWave, runObservationEffects, runWorkClock, toolPolicyPort }
}

import { toolHandles, programHandles } from "./run-tool-handles.ts"
import { effectCapabilities } from "./run-effect-capabilities.ts"
import { joinHost } from "./host-executor.ts"
import type { RunCapabilities } from "./run-capabilities.ts"
import { createApprovalRequest } from "../../agent/tool/approval.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { releaseEffects, finishDetached, settleTools } from "./run-effect-lifetime.ts"
import { runToolAround } from "./run-tool-around.ts"
import { performLifecycleWave } from "./run-lifecycle-wave.ts"
import { runObservationEffects } from "./run-observation-effects.ts"
import { aroundOutcome, toolFaultSink } from "./run-engine-tools.ts"
import { runWorkClock } from "./run-work-clock.ts"
import { toolPolicyPort } from "./run-tool-policy.ts"
import { modelPorts, type ModelOptions } from "./run-engine-model.ts"

export type EffectOptions = ModelOptions<RunCapabilities>

export function effectPorts() {
  return { ...modelPorts(), toolHandles, programHandles, effectCapabilities, joinHost,
    createApprovalRequest, releaseEffects, runAbortScope, settleTools, finishDetached,
    runToolAround, performLifecycleWave, runObservationEffects, aroundOutcome, toolFaultSink, runWorkClock, toolPolicyPort }
}

import { memberIdentity } from "./run-entropy.ts"
import { NOOP_OBSERVATION_PORT } from "../../observation/index.ts"
import type { AgentSession } from "../../agent/define/session.ts"
import type { ManagedBinding } from "./run-team-admission.ts"
import { hasRun } from "./run-engine-session.ts"

/** Rust decides from these values how it drives the worker. */
export function driveFacts({ definition, options }: AgentSession,
  live: { lead: AgentSession; reportWorker?: unknown; reportWake?: unknown }, timeout: unknown) {
  return {
    leadRuns: hasRun(live.lead),
    first: memberIdentity(),
    format: definition.outputFormat?.type, skills: definition.skills.length, extra: options.skills?.length,
    mode: definition.mode, native: definition.nativeTools.length, instructions: definition.instructions.length,
    noop: options.observation === NOOP_OBSERVATION_PORT, timeout: timeout !== undefined,
    requestBytes: options.runtimeLimits?.maxModelRequestBytes,
    lifecycle: options.lifecycleHooks !== undefined, sessionObserver: options.onEvent != null,
    visitor: live.reportWorker !== undefined || live.reportWake !== undefined,
  }
}

// Preserve object spread and the caller-visible array reduction.
export function leadLayers(order: ManagedBinding["leadLayers"], sources: Record<string, object>) {
  return order.reduce((result, key) => ({ ...result, ...sources[key] }), {})
}

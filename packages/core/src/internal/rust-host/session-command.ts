import { diagnosticErrorCode } from "../../errors/diagnostic-code.ts"
import type { RunCapabilities } from "./run-capabilities.ts"
import type { SessionStart } from "./run-commands.ts"
import type { RunEffects } from "./run-commands.ts"
import { historyPacketMarker } from "./run-engine-history-packet.ts"
import { runSpanId } from "./run-entropy.ts"
import { modelRequestLimit } from "./run-model-input.ts"
import { observationStart } from "./run-observation-effects.ts"
import { sessionTrace } from "./run-request.ts"
import { toolRegistrations } from "./run-registrations.ts"
import type { Prepared } from "./session-prepare.ts"

function sourceFacts(drive: Prepared, slots: RunCapabilities) {
  const skills = slots.discoverSkills !== undefined
  const runtime = slots.prepareToolSources !== undefined
  const programs = slots.programHost !== undefined
  if (!(skills || runtime || programs)) return
  const contexts = programs && !runtime && drive.tools.some(tool => tool.experimentalProgramContext !== undefined)
  return { skills, runtime, contexts }
}

function startLifecycle(drive: Prepared) {
  const { state, inputs, owner, instructions, profile } = drive
  if (drive.sourceFailed || !state.lifecycle) return
  const background = state.lifecycle.drain()
  const worker = profile.worker ? { ...profile.worker, task: inputs.team?.lifecycleTask } : undefined
  return {
    background, transferred: state.lifecycle.transferred(), once: !!state.lifecycleRun?.oneShot, worker,
    conversationId: owner.conversationId, instructions: profile.instructionId ?? undefined,
    overlay: instructions !== undefined,
  }
}

function options(drive: Prepared) {
  const { definition, inputs, request, owner, observation, forced, grant, invocation } = drive
  const callerTools = drive.caller?.schemas
  const strictInput = grant.strictInput
  const structuredOutput = drive.format?.type === "json_schema"
  const toolsDisabled = definition.toolChoice === "none"
  const nativeTools = !!definition.nativeTools?.length
  const validateOutput = invocation.validateOutput !== undefined
  const start = observation === undefined ? undefined : observationStart(observation,
    owner.options.observationResource, definition.id, owner.conversationId)
  const requestLimit = modelRequestLimit(inputs.maxModelRequestBytes, request, forced)
  const encodedHistory = grant.run.probeHistory ? historyPacketMarker(inputs.registry, request.provider) : undefined
  return { callerTools, strictInput, structuredOutput: structuredOutput || undefined, toolsDisabled: toolsDisabled ||
    undefined, nativeTools: nativeTools || undefined, validateOutput: validateOutput || undefined,
    observation: start, requestLimit, encodedHistory } as const
}

function routes(drive: Prepared) {
  const { grant: { run }, request, owner, definition, forced, schemas, stream } = drive
  const route = run.model ? { provider: request.provider, model: request.model } : undefined
  const pressure = drive.pressure ? { system: request.system, limit: request.maxTokens } : undefined
  const listens = run.publish && stream !== undefined
  const traceDetails = run.publish ? sessionTrace(definition, owner, request, forced, schemas) : undefined
  return { route, pressure, listens: listens || undefined, traceDetails }
}

export function startCommand(drive: Prepared, slots: RunCapabilities, effects: RunEffects): SessionStart {
  const { scope, ids, binding, programs, input, callbackFacts, grant, runId } = drive
  const aborted = scope.signal.aborted ? { code: diagnosticErrorCode(scope.signal.reason) } : undefined
  const route = routes(drive)
  const lifecycle = callbackFacts === undefined ? undefined : startLifecycle(drive)
  const modelHost = effects.modelHost
  const stamp = effects.stamp()
  const spanId = grant.run.publish ? runSpanId() : undefined
  const sessionSources = sourceFacts(drive, slots)
  const projectedTools = grant.run.projectTeam ? toolRegistrations(drive.tools) : undefined
  const command = {
    runId, traceId: ids.traceId, reportTraceId: ids.reportTraceId, aborted, ...route,
    sourceFailed: drive.sourceFailed || undefined, callbackFacts, lifecycle, stamp, spanId, input,
    memoryBinding: binding, programs, modelHost, sessionSources, projectedTools, ...options(drive),
  }
  const entries = Object.entries(command).filter(([, value]) => value !== undefined)
  return Object.fromEntries(entries) as unknown as SessionStart
}

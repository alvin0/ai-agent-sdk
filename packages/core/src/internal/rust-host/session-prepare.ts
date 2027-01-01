import { questionTool } from "./run-user-input-effect.ts"
import { pressureCallback } from "./run-pressure.ts"
import { PreparationGrant } from "./run-guard-limits.ts"
import { resolveCompactionConfig } from "../../agent/memory/compaction-config.ts"
import { renderSession } from "./agent-session-system-instructions.ts"
import { capturedInputs } from "./run-engine.ts"
import { driveIdentity, flow, runSlots } from "./run-engine-session.ts"
import { runEffects } from "./run-engine-effects.ts"
import { publisher } from "./run-engine-stream.ts"
import { runSpanId, runTraceId } from "./run-entropy.ts"
import { ownedMemoryStore } from "./run-memory-store-effect.ts"
import { messageOwners } from "./run-model-input.ts"
import { admitEntry } from "./run-program-capabilities.ts"
import { invocationContext, sessionRequest } from "./run-request.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { sessionProfile } from "./session-bindings.ts"
import { ownedSessionBroker, projectedTools, selectTools } from "./session-catalog.ts"
import { startCommand } from "./session-command.ts"
import { projectSurface } from "./session-projection.ts"
import type { SessionDrive } from "./session-launch.ts"

interface Caller { prompt?: string; schemas?: unknown }
type Setup = ReturnType<typeof setup>
type Ready = Parameters<SessionDrive["state"]["drive"]>
export type Prepared = ReturnType<typeof retain> & { callbackFacts?: object; pressure?: boolean; sourceFailed?: true }

function identity({ grant, inputs, stream }: Setup) {
  switch (grant.run.identity) {
    case "session": return { traceId: inputs.traceId!, reportTraceId: runTraceId(), parentSpanId: runSpanId(),
      firstModel: undefined }
    case "delivery": return stream!
    default: return driveIdentity()
  }
}

function setup(drive: SessionDrive) {
  const { owner, state } = drive
  const { definition, options } = owner
  const inputs = capturedInputs(options)
  const { team } = inputs
  const tools = drive.grant.run.projectTeam ? projectedTools(owner) : state.tools
  const profile = sessionProfile(owner)
  const selected = selectTools(tools, state.toolSlots)
  const surface = projectSurface(profile.surface, profile.interactive, selected, owner.definition.nativeTools)
  const managed = state.managedConfiguration
  const caller = managed == null ? undefined : (team?.team as { caller?: Caller } | undefined)?.caller
  const source = (managed ?? options).tools
  return Object.assign(drive, { definition, inputs, tools, profile, context: profile.bindings,
    ...surface, caller, source, scope: drive.scope!, stream: drive.stream, runId: drive.runId! })
}

function instructions({ context, inputs, instructions }: Setup, prompt?: string) {
  if (prompt !== undefined) return prompt
  return context.instructions === "team" ? inputs.team?.instructions : instructions
}

function request(drive: Setup) {
  const { owner, state, caller, grant: { run }, definition,
    profile, invocation, modelTools, scope } = drive
  const prompt = caller?.prompt
  const overlay = instructions(drive, prompt)
  const refresh = prompt !== undefined || run.refresh
  const system = refresh ? renderSession(owner, profile, overlay, profile.system.source) : state.system
  const forced = refresh && profile.refresh === "forced" ? flow<string>("forced", system) : state.forcedSystem
  const format = (run.format === "invocation" ? invocation : definition).outputFormat
  const request = sessionRequest(definition, invocation, owner.callConfig(invocation), system || undefined,
    modelTools.length ? modelTools : undefined, format, scope.signal)
  return { request, overlay, format, forced }
}

function policy({ profile, owner }: Setup) {
  switch (profile.compaction) {
    case "definition": return owner.definition.compaction
    case "session":
      return resolveCompactionConfig(owner.options.compaction as Parameters<typeof resolveCompactionConfig>[0])
    default: return false
  }
}

function programs({ owner, definition }: Setup) {
  const experimentalPrograms = owner.options.experimentalPrograms
  const { nativeTools, toolChoice } = definition
  if (!experimentalPrograms) return
  return admitEntry({ experimentalPrograms, nativeTools, toolChoice, restricted: undefined }, "Programs").plan.programs
}

function retain(drive: Setup, memory: ReturnType<typeof ownedMemoryStore>) {
  const model = request(drive)
  const ids = identity(drive)
  const { owner, configuration, profile, context, definition } = drive
  const call = invocationContext(definition, owner)
  const compaction = policy(drive)
  const observation = profile.observed ? owner.options.observation : undefined
  const prepare = configuration?.prepareTools
  const admitted = programs(drive)
  const question = admitted === undefined ? undefined
    : questionTool(profile.interactive, ownedSessionBroker(owner))
  const programSource = context.programSource === "static" ? undefined : drive.source
  const binding = drive.grant.run.memory === "bind" ? {
    config: memory!.descriptor, agentId: definition.id, conversationId: owner.conversationId,
  } : undefined
  return Object.assign(drive, model, { call, ids, compaction, observation, binding, prepare, programs: admitted,
    ...admitted === undefined ? {} : { question, programSource, runtimeTools: [] } })
}

function callbacks(drive: Prepared, slots: ReturnType<typeof runSlots>) {
  const { grant: { run }, profile, prepare, programs } = drive
  if (drive.stream && drive.stream.events === undefined) slots.publishEvents = false
  if (profile.compaction !== "disabled") slots.maintain = pressureCallback(drive)
  if (run.managed || run.discovery || prepare || programs) {
    flow("bindCallbacks", drive, slots)
  }
  if (prepare === undefined) return
  try {
    flow("captureSources", drive, slots)
  } catch (sourceFailure) {
    Object.assign(drive, { sourceFailure, sourceFailed: true })
  }
}

const ignore = () => {}

export function prepare(value: SessionDrive): Ready {
  const entry = setup(value)
  const memory = ownedMemoryStore(entry.configuration)
  const drive: Prepared = retain(entry, memory)
  const { inputs, request, tools, call, ids, state, binding, stream, owner } = drive
  const slots = runSlots(drive, ids.reportTraceId, ids.parentSpanId, memory, drive.observation,
    ownedSessionBroker(owner), kinds => {
      const flags = preparation(drive, kinds)
      drive.pressure = (flags & PreparationGrant.pressure) !== 0
      return flags
    })
  callbacks(drive, slots)
  messageOwners.set(request, state.engine)
  const effects = runEffects(inputs.registry, request, tools, call, undefined, slots, ids.firstModel)
  const { callerStores } = state.engine as { callerStores?: { errors: unknown } }
  if (callerStores !== undefined) callerStores.errors = effects.errors
  Object.assign(drive, { effects })
  const command = startCommand(drive, slots, effects)
  const publish = !binding && !stream ? ignore : publisher(stream, binding ? state : undefined)
  return [command, effects, publish, stream?.events]
}

// Only option kinds and presence bits enter the packet, never references to a session.
let previous: { packet: string; flags: number } | undefined
function preparation(drive: Prepared, kinds: string) {
  const prepare = { kinds, skills: !!drive.grant.run.discovery, programs: drive.programs !== undefined,
    runtime: drive.prepare !== undefined,
    callbacks: drive.callbackFacts !== undefined, caller: drive.caller !== undefined }
  const packet = JSON.stringify({ purpose: { prepare }, nodes: [] })
  if (previous?.packet === packet) return previous.flags
  const flags = Number(requireRustRuntime().admitSessionEntry(packet))
  previous = { packet, flags }
  return flags
}

import { performWire } from "./host-executor.ts"
import { sessionProfile } from "./session-bindings.ts"
import { memberTrace, memberRequest } from "./run-request.ts"
import { agentPolicy } from "./agent-policy.ts"
import { queueBindings } from "./run-team-setup-batch.ts"
import { type RunCapabilities, sessionTimers, workerTiming, workerTools } from "./run-capabilities.ts"
import { observationStart } from "./run-observation-effects.ts"
import { programQuestion } from "./run-program-question.ts"
import { programConfig } from "./run-program-capabilities.ts"
import { programGenerations } from "./run-program-host.ts"
import { programRequestWidths } from "./run-model-input.ts"
import type { ProgramBinding } from "./run-program-port.ts"
import { discoverRunSkills } from "./run-skill-discovery.ts"
import type { AgentResponse, AgentSession } from "../../agent/define/session.ts"
import type { ManagedAgentTeamOptions } from "../../agent/team/managed-types.ts"
import { openWorkerObservation, type WorkerObservation } from "./run-worker-observation.ts"
import { freezePacket } from "./freeze-packet.ts"
import { memberIdentity, runSpanId } from "./run-entropy.ts"
import { runEffects, sessionSources } from "./run-engine-effects.ts"
import type { ConfiguredWorker } from "./run-worker-setup.ts"
import type { MemberEffectTransport } from "./run-team-sessions.ts"
import { modelSurface, compactionPolicy, inheritedWorkerTools, ownedSessionBroker, ownedSessionSystem, selectToolSlots, type SessionData } from "./run-engine-session.ts"
import { performCompaction } from "./run-engine-compaction.ts"
import { checkRunPublication, reportedFailure } from "./run-session-response.ts"

/** A member port already has its config and transcript. Supply its registered host capabilities. */
export async function driveManagedMember(
  lead: AgentSession, prepared: ConfiguredWorker, transport: MemberEffectTransport,
  parent: AbortSignal, observer: WorkerObservation,
  sessionTools: ReturnType<typeof import("./run-team-grants.ts").controlGrants>["sessionTools"],
  onEvent?: ManagedAgentTeamOptions["onWorkerEvent"],
): Promise<void> {
  const { agent: owner, worker: member, catalog } = prepared
  const { definition } = owner
  const { driver } = prepared
  const { memberHost, facade } = queueBindings()
  const delivery = memberHost.delivery[driver.delivery]
  const visitor = !delivery.trace ? undefined : openWorkerObservation(
    parent, event => onEvent!(member.name, event), observer,
  )
  const signal = visitor?.signal ?? parent
  const tools = prepared.useLeadTools ? inheritedWorkerTools(lead) : catalog.tools
  const scope = driver.scope === "setup" ? prepared.toolScope : transport.toolScope
  const callable = selectToolSlots(tools, scope?.slots)
  const nativeTools = driver.domain ? definition.nativeTools : memberHost.emptyNative
  const broker = ownedSessionBroker(owner)
  const { schemas: available, staticSchemaCount, modelTools: schemas } = modelSurface(owner, callable, nativeTools)
  const { surface, bindings } = sessionProfile(owner)
  const callableSchemas = available.slice(0, staticSchemaCount)
  const request = memberRequest(definition, owner.callConfig(),
    ownedSessionSystem(owner, transport.instructions, driver.domain), schemas, signal)
  const { runId, traceId, reportTraceId, parentSpanId, firstModel } = memberIdentity()
  const { providerOptions } = definition
  const modelContext = providerOptions === undefined ? undefined : { providerOptions }
  const compaction = compactionPolicy(owner)
  let data: SessionData | undefined
  const programs = programConfig(owner.options.experimentalPrograms, nativeTools, definition.toolChoice, scope?.restrictDomain)
  const question = programs === undefined ? undefined
    : programQuestion(driver.interactive, broker, owner.runtimeLimits.userInputTimeoutMs)
  const programTools = { chosen: callable, question: question === undefined ? [] : [question] }
  const observation = driver.observe ? owner.options.observation : undefined
  const registry = owner.options.registry
  const slots: RunCapabilities = {
    runId, traceId: reportTraceId, parentSpanId, conversationId: member.conversationId, agentId: member.agentId,
    hasNativeTools: driver.native, publishEvents: driver.publish,
    observation, contextSections: owner.contextSections, hooks: owner.options.hooks, policies: owner.options.interceptors,
    discoverSkills: driver.discover ? async () => {
      await discoverRunSkills(owner, signal)
      request.system = ownedSessionSystem(owner, transport.instructions, driver.domain)
      return { requestLimit: undefined }
    } : undefined,
    programHost: programs === undefined ? undefined : {
      question, binding: (data ??= transport.data()) as SessionData & ProgramBinding,
      generation: programGenerations(), source: name => callable.find(tool => tool.name === name),
    },
    captureRequestCatalog: programs === undefined ? undefined : () => ({
      tools: [...callable], schemas: callableSchemas, allSchemas: schemas,
      mode: (tool, args) => agentPolicy("teamPortFacadeMode", tool.isConcurrencySafe?.(args)),
      ...programRequestWidths(owner.runtimeLimits.maxModelRequestBytes, request, schemas,
        surface.question.flatMap(key => programTools[key]).map(tool => tool.name), undefined),
    }),
    trailingSchemas: driver.domain ? bindings.trailingSchemas : surface.trailing,
    managedControl: name => sessionTools(member.name).find(tool => tool.name === name),
    lifecycle: catalog.lifecycle,
  }
  workerTiming(owner, slots)
  slots.userInput = broker
  workerTools(owner, slots)
  slots.contextScope = { agentId: member.agentId, conversationId: member.conversationId }
  slots.maintain = compaction === false ? undefined
    : (trigger, effects) => performCompaction(owner, data ??= transport.data(), {}, compaction, signal, {
      trigger, tools: callableSchemas, additionalInstructions: transport.instructions, effects,
    })
  sessionTimers(owner, slots)
  const effects = runEffects(registry, request, tools, modelContext, undefined, slots, firstModel)
  const failures = {
    cause(cause: unknown) { throw cause },
    reported(cause: unknown, response: AgentResponse) { throw reportedFailure(cause, response.report) },
  }
  const { cancelled, unpublished, published } = memberHost.failure
  let closeFailure: (cause: unknown) => void = failures[unpublished]
  try {
    const running = transport.drive({
      modelHost: effects.modelHost,
      programs,
      sessionSources: sessionSources(slots, callable),
      observation: observation === undefined ? undefined
        : observationStart(observation, owner.options.observationResource, member.agentId, member.conversationId),
      input: undefined, runId, traceId, reportTraceId, stamp: effects.stamp(),
      spanId: visitor === undefined ? undefined : runSpanId(),
      traceDetails: visitor === undefined ? undefined : memberTrace(member, request, schemas),
      lifecycle: catalog.lifecycle === undefined ? undefined : {
        conversationId: member.conversationId,
        instructions: driver.instructions ? definition.id : undefined,
        overlay: memberHost.overlay,
      },
      structuredOutput: driver.structured, nativeTools: driver.nativeTools,
    }, effects, packet => {
      if (packet.eventsReady) visitor?.notify(packet.events)
    }, visitor?.events)
    const accept = (result: Awaited<typeof running>): AgentResponse => {
      if (!result) return performWire(delivery.empty, { get observed() { return new Error(facade.observed) } })
      const response = freezePacket(result.response)
      closeFailure = cause => failures[published](cause, response)
      checkRunPublication(result, response, effects.errors)
      try { signal.throwIfAborted() } catch (cause) { failures[cancelled](cause, response) }
      return response
    }
    if (!visitor) { accept(await running); return }
    const result = running.then(accept)
    await visitor.deliver(runId, reportTraceId, result)
    await result
  } finally {
    try {
      await effects.close()
    } catch (cause) {
      closeFailure(cause)
    } finally {
      data?.free?.()
      visitor?.dispose()
    }
  }
}

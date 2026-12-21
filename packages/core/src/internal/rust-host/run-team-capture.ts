import type { ManagedAgentTeamOptions } from '../../agent/team/managed-types.ts'
import type { teamDeliveryConfig } from './run-team-delivery-config.ts'
import type { AgentSession } from '../../agent/define/session.ts'
import { workerLimits } from './run-request.ts'
import { memberHooks, type workerGuards } from './run-worker-setup.ts'
import { runTraceId } from './run-entropy.ts'
import type { ManagedBinding } from "./run-team-admission.ts"

export function leadSessionOptions(options: ManagedAgentTeamOptions, plan: ManagedBinding) {
  const leadOptions = options.leadSessionOptions
  const sources = {
    options: leadOptions,
    hooks: memberHooks(plan.hooks, options.lifecycleHooks, leadOptions?.lifecycleHooks),
    registry: { registry: options.registry },
  }
  return plan.leadLayers.reduce<Partial<import("../../agent/define/session.ts").AgentSessionOptions>>(
    (result, key) => ({ ...result, ...sources[key] }), {},
  ) as import("../../agent/define/session.ts").AgentSessionOptions
}

export function captureTeamConfiguration(
  options: ManagedAgentTeamOptions, delivery: NonNullable<ReturnType<typeof teamDeliveryConfig>>,
  opened: { at: string; monotonicMs: number }, lead: AgentSession, config: unknown,
  teamId: string, leadName: string, customDelivery: boolean, observers: ReadonlySet<unknown>,
  plan: { workerUsesLeadTools: boolean }, binding: ManagedBinding, guards: ReturnType<typeof workerGuards>,
) {
  const leadOptions = options.leadSessionOptions
  return {
    liveSettlement: true,
    delivery: delivery.delivery,
    messageByteLimit: delivery.messageByteLimit,
    identitySeed: runTraceId(),
    openedAt: opened,
    leadConversationId: lead.conversationId,
    leadOnlyTools: options.leadOnlyTools,
    leadDescription: options.leadDescription,
    collaboration: binding.collaboration ? {
      ...options.collaboration as object,
      workerTimeoutMs: options.workerTimeoutMs,
      leadHookTimeoutMs: leadOptions?.runtimeLimits?.hookTimeoutMs,
    } : undefined,
    customDelivery: customDelivery || undefined,
    teamId: teamId,
    leadName: leadName,
    ...workerLimits(options),
    lead: config,
    workerUsesLeadTools: plan.workerUsesLeadTools,
    missingWorkerGuards: plan.workerUsesLeadTools ? guards(options.workerSessionOptions) : undefined,
    ...binding.access,
    roles: options.roles, delegationMode: options.delegationMode, requireWorkerText: options.requireWorkerText,
    defaultSpawnContext: options.defaultSpawnContext, workerTools: binding.workerTools ?? undefined,
    modelToolSurface: options.modelToolSurface, progressLimits: binding.progress ? options.progressUpdates : undefined,
    observeProgress: observers.size !== 0, writeScopePolicy: options.writeScopePolicy,
  }
}

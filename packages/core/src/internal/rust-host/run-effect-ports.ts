import { policyLifecycle, failureReceipt } from "./run-effect-policy.ts"
import { toolHandles } from "./run-tool-handles.ts"
import { effectCapabilities } from "./run-effect-capabilities.ts"
import { toolBatch } from "./run-tool-batch.ts"
import type { RunCapabilities } from "./run-capabilities.ts"
import { captureEffectEntry } from "./run-profiles.ts"
import { bindEffectLogger, approvalBinding, releaseEffects, aroundLease, releaseAround, finishDetached, type AroundLease } from "./run-effect-lifetime.ts"
import { runToolAround, type DetachedAroundTicket } from "./run-tool-around.ts"
import { performLifecycleWave } from "./run-lifecycle-wave.ts"
import type { EffectLease } from "./run-leases.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import { runObservationEffects } from "./run-observation-effects.ts"
import { aroundOutcome, toolFaultSink } from "./run-engine-tools.ts"
import { runWorkClock } from "./run-work-clock.ts"
import { toolPolicyPort } from "./run-tool-policy.ts"
import { runModelPort, type ModelOptions } from "./run-engine-model.ts"
import type { Effect, Completion } from "./run-protocol.ts"

export type EffectOptions = ModelOptions<RunCapabilities>
export function bindEffectPorts(
  registry: EffectLease["registry"], request: EffectLease["request"], ...options: EffectOptions
) {
  const [, record, direct] = options
  const signal = request.signal!
  const plan = captureEffectEntry(direct !== undefined, record !== undefined, direct?.observation !== undefined,
    direct?.logger !== undefined, direct?.exactStreamLimit === true, direct?.publishEvents === true, !!direct?.workTime)
  const work = plan.measure ? runWorkClock() : undefined
  const errors: unknown[] = []
  const observer = plan.observe ? runObservationEffects(direct!.observation!) : undefined
  const model = runModelPort(registry, signal, plan, ...options)
  const { callbacks, bindRunLogger, loggerContext } = bindEffectLogger(direct, model, plan.bindLogger)
  let enteredBeforeStep = false
  const fault = toolFaultSink(errors)
  const { errors: diagnostics } = plan.rows
  const teardown = () => direct?.toolTeardownMs ?? plan.rows.teardown
  const leases = toolHandles(signal, direct?.programHost !== undefined, fault, callbacks,
    teardown)
  const { started, programs, timers, retireTimer, inFlightTools, forget, capability, store,
    launchTool, launchTimedTool } = leases
  let activePolicy: { slot: number; port: ReturnType<typeof toolPolicyPort> } | undefined
  let around: AroundLease | undefined
  const resultWave: EffectLease["resultWave"] = (wave, payload, signal) => {
    let handle = 0
    return effectReceipt("resultWave", direct, wave, payload, signal, () => handle++, performLifecycleWave)
  }
  function openPolicy(slot: number) {
    if (activePolicy?.slot === slot) return activePolicy.port
    activePolicy?.port.close(new Error(diagnostics.policy))
    const port = toolPolicyPort(direct?.policies ?? [], {
      lifecycle: policyLifecycle(direct),
      approve: approvalBinding(direct),
      context: id => capability(id).context,
      replace(id, input) {
        const { tool, context, slot } = capability(id)
        const args = tool.tool.parse === undefined ? input : tool.tool.parse(input)
        return store({ slot, tool: { ...tool, args }, context: { ...context, args } })
      },
      error: error => errors.push(error) - 1,
      getError: id => errors[id],
    }, timers.has(slot))
    activePolicy = { slot, port }
    return port
  }
  function failed(id: number, cause: unknown): Completion {
    return failureReceipt(fault, id, cause)
  }
  function closeAround() {
    const previous = around
    if (previous === undefined) return undefined
    around = undefined
    const reason = signal.reason ?? new Error(diagnostics.continuation)
    return releaseAround(previous, reason, forget, teardown)
  }

  function publishDetached(ticket: DetachedAroundTicket | undefined): void {
    if (ticket === undefined) return
    const work = around
    const handle = direct?.takeDetachedAround?.(ticket.id)
    const error = plan.rows.leases.detached[Number(work !== undefined) | Number(handle !== undefined) << 1]
    if (error) throw new Error(diagnostics[error])
    around = undefined
    for (const [id, { slot, retain }] of work!.capabilities) if (!retain) forget(slot, id)
    finishDetached(work!, handle!, ticket)
  }
  function startAround(effect: Extract<Effect, { kind: "startTool" }>, first: NonNullable<Extract<Effect, { kind: "startTool" }>["around"]>): void {
    if (first.fresh) {
      const previous = closeAround()
      const error = plan.rows.leases.previous[Number(previous !== undefined)]
      if (error) throw new Error(diagnostics[error])
      const { deadlines, capabilities, scope, active } = aroundLease(signal)
      const port = runToolAround(direct?.policies ?? [], {
        context: id => capability(id, capabilities).context,
        fault(cause) {
          const { error, diagnostic } = fault(cause)
          return { error, diagnostic }
        },
        getError: id => errors[id],
        execute(id) {
          const { tool, slot, context: { turn, step } } = capability(id, capabilities)
          const deadline = deadlines.get(slot)
          const executionSignal = timers.get(slot)?.signal ?? scope.signal
          const launch = () => deadline === undefined
            ? launchTool(tool, turn, step, executionSignal, active)
            : launchTimedTool(slot, tool, turn, step, deadline, executionSignal, active)
          const result = work === undefined ? launch() : work.measure(slot, plan.rows.work[Number(!!tool.tool.awaitsPerson)]!, launch)
          return result instanceof Promise ? result.then(aroundOutcome) : aroundOutcome(result)
        },
      })
      around = { port, deadlines, capabilities, scope, active }
    }
    const error = plan.rows.leases.opening[Number(around !== undefined) | Number(!!around?.deadlines.has(effect.slot)) << 1]
    if (error) throw new Error(diagnostics[error])
    around!.deadlines.set(effect.slot, effect.deadline)
    const original = capability(effect.args)
    const timer = timers.get(effect.slot)
    around!.capabilities.set(effect.args, timer === undefined ? original
      : { ...original, context: { ...original.context, signal: timer.signal } })
    if (timer !== undefined && "invocation" in first.action) {
      around!.port.watch(effect.slot, first.action.invocation, timer)
    }
    around!.port.dispatch(first.action)
  }

  const host = effectCapabilities({
    registry, request, signal, direct, model, work, observer, timers, failed, retireTimer, forget, resultWave, loggerContext,
    remember(args, snapshot) { if (programs) capability(args).checkpoint = snapshot },
    entered() { enteredBeforeStep = true },
  })
  let pendingBatch: ReturnType<typeof toolBatch> | undefined
  const batch = () => pendingBatch ??= toolBatch({
    started, timers, failed, retireTimer, forget, errors, signal, programs, inFlightTools,
    scope: leases.scope, teardown: teardown(),
    metadata(slot, value) {
      const id = leases.current(slot)
      if (id != null) capability(id).metadata = value
    },
  })
  return {
    model, callbacks, bindRunLogger, observer, errors, leases, work, resultWave, host, fault, failed,
    batch, openPolicy, startAround, publishDetached,
    get activePolicy() { return activePolicy },
    get around() { return around },
    get enteredBeforeStep() { return enteredBeforeStep },
    closePolicy() {
      activePolicy?.port.close(new Error(diagnostics.policy))
      activePolicy = undefined
    },
    close() {
      return releaseEffects(host, leases, model, batch, activePolicy?.port, () => signal.reason ?? errors.at(-1), closeAround)
    },
  }
}

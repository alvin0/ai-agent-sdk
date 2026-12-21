import { effectReceipt } from "./run-effect-binding.ts"
import type { EffectLease as Handles } from "./run-leases.ts"
import type { AgentMaintenanceEvent } from "../../agent/loop/event-types.ts"
import type { HookContext } from "./run-engine-effects.ts"
import type { Completion, Effect, Control } from "./run-protocol.ts"
import type { GenerateOptions } from "../../contract/index.ts"
import { invokeTimedHook } from "./run-hook-timing.ts"
import { modelInput } from "./run-model-input.ts"
import { defaultTeardownMs } from "./run-settlement.ts"
import { runUserInputEffect } from "./run-user-input-effect.ts"
import { ModelError } from "../../errors/model-error.ts"
import { ToolError } from "../../agent/tool/errors.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { messageOf } from "../../errors/thrown-value.ts"

export function effectCapabilities(handles: Handles) {
  const { registry, request, signal, direct, model, work, observer, timers, loggerContext } = handles
  let checkpointRequest: { id: number; input: GenerateOptions } | undefined
  function release() { checkpointRequest = undefined }
  async function perform(effect: Exclude<Effect, Control>, context?: HookContext): Promise<Completion> {
    const { id } = effect
    const snapshot = context?.snapshot
    function invokeHook<T>(callback: (hookSignal: AbortSignal) => T | PromiseLike<T>, caller = signal) {
      const timing = context?.hookTiming
      return timing === undefined ? callback(caller) : invokeTimedHook(caller, timing, callback)
    }
    try {
      switch (effect.kind) {
        case "checkpointModel": {
          const input = modelInput(request, effect, context?.modelTools, direct?.forcedSystem, direct?.trailingSchemas)
          try {
            await invokeHook(signal => direct!.hooks!.checkpoint!({
              kind: "before-model-request", request: input, snapshot: deepFreeze(snapshot!), signal,
            }))
            checkpointRequest = { id, input }
            return { kind: "checkpointModel", id }
          } catch (error) { return effectReceipt<Completion>("checkpointModelFailure", id, error, messageOf) }
        }
        case "checkpointTool": {
          const invoke = (caller: AbortSignal) => Promise.resolve(invokeHook(signal => direct!.hooks!.checkpoint!({
            kind: "before-tool-dispatch", call: deepFreeze(effect.call), snapshot: deepFreeze(snapshot!), signal,
          }), caller))
          const timer = timers.get(effect.slot)
          try {
            const result = timer ? await timer.read(invoke) : (await invoke(signal), undefined)
            return effectReceipt<Completion>("checkpoint", handles, effect, result, snapshot)
          } catch (error) {
            return effectReceipt<Completion>("checkpointFailure", handles, effect, error, ToolError, messageOf)
          }
        }
        case "maintain": {
          const maintain = direct?.maintain
          if (!maintain) return effectReceipt<Completion>("maintain")
          try {
            await maintain(effect.trigger, { context: model.invocationContextForProvider, observer,
              openScope: model.beginObservationScope, finishScope: model.takeObservationReceipt })
            return { kind: "maintenanceComplete", id, failed: false }
          } catch { return { kind: "maintenanceComplete", id, failed: true } }
        }
        case "spillToolOutput": {
          const { text, toolName, callId } = effect.request
          try {
            const saved = await direct!.spillStore!.save(text, { toolName, callId })
            return effectReceipt<Completion>("spill", id, saved)
          } catch { return { kind: "toolOutputSpilled", id, record: undefined } }
        }
        case "beforeStep":
        case "requestError":
        case "terminalHook": {
          const events: AgentMaintenanceEvent[] = []
          const task = effectReceipt<{ pending: unknown; complete(value: unknown): Completion }>("turnHook", {
            effect, direct, context, snapshot, invoke: invokeHook, logger: loggerContext, events, deepFreeze,
            entered: handles.entered, signal, async emit(event: AgentMaintenanceEvent) { events.push(event) },
          })
          return task.complete(await task.pending)
        }
        case "afterToolBatch": {
          const calls = deepFreeze(effect.calls)
          const hook = await invokeHook(signal => effectReceipt<ReturnType<Handles["resultWave"]> | undefined>("afterBatch", handles, effect, calls, signal))
          return { kind: "hookComplete", id, ...(hook === undefined ? {} : { hook }) }
        }
        case "resolveModelInput": {
          const info = await registry.resolveModelInfo(request.provider, request.model, signal)
          return { kind: "modelInputResolved", id, model: info.id, modalities: info.inputModalities }
        }
        case "rejectModelInput": throw new ModelError(effect.message, effect.code)
        case "model": return await model.dispatch(id,
          modelInput(request, effect, context?.modelTools, direct?.forcedSystem, direct?.trailingSchemas),
          context?.modelWaitMs, context?.step?.plan)
        case "dispatchModel": {
          const input = effectReceipt<GenerateOptions>("checkpointedModel", checkpointRequest, effect.request)
          release()
          return await model.dispatch(id, input, context?.modelWaitMs, context?.step?.plan)
        }
        case "userInput": {
          const invoke = () => runUserInputEffect(direct!.userInput!, effect.request, effect.timeoutMs, signal)
          const answer = await (work === undefined ? invoke() : work.measure(effect.slot, "person", invoke))
          return { kind: "userInputSettled", id, answer }
        }
        case "renderToolError": return effectReceipt<Completion>("callback", effect, direct)
        case "pull": return await model.pull(id, context?.modelWaitMs)
        case "closeModel": return await model.closeForFailure(id, effect.abortMessage, effectReceipt<number>("modelTeardown", direct, defaultTeardownMs))
      }
    } catch (error) {
      return handles.failed(id, error)
    }
  }
  return { perform, release }
}

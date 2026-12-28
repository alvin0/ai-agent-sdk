import { effectReceipt } from "./run-effect-binding.ts"
import type { EffectLease as Handles } from "./run-leases.ts"
import type { AgentMaintenanceEvent } from "../../agent/loop/event-types.ts"
import type { HookContext } from "./run-engine-effects.ts"
import type { Completion, Effect, Control } from "./run-protocol.ts"
import { invokeTimedHook } from "./run-hook-timing.ts"
import { modelInput } from "./run-model-input.ts"
import { runUserInputEffect } from "./run-user-input-effect.ts"
import { ModelError } from "../../errors/model-error.ts"
import { ToolError } from "../../agent/tool/errors.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { messageOf } from "../../errors/thrown-value.ts"
import { safeErrorRecord } from "../../observation/index.ts"

type Task = { immediate: boolean; complete: ((value: unknown) => Completion) | undefined;
  reject: ((error: unknown) => Completion) | undefined }
const host = { invokeTimedHook, modelInput, runUserInputEffect, ModelError, ToolError, deepFreeze, messageOf,
  safeErrorRecord,
  events() {
    const events: AgentMaintenanceEvent[] = []
    return { events, async emit(event: AgentMaintenanceEvent) { events.push(event) } }
  },
}

function handoff(context?: HookContext) {
  return context?.handoff ?? 0
}

export function effectCapabilities(handles: Handles, issue: (task: Task) => Completion | Promise<Completion> =
  task => effectReceipt("issue", task)) {
  const { registry, request, signal, direct, model, work, observer, timers, loggerContext } = handles
  const port = { registry, request, signal, direct, model, work, observer, timers, loggerContext,
    checkpoint: undefined }
  async function perform(effect: Exclude<Effect, Control>, context?: HookContext): Promise<Completion> {
    const id = effect.id
    const task = { effect, id, context, snapshot: context?.snapshot, port, handles, host,
      immediate: false, complete: undefined, reject: undefined } as Task
    try {
      try {
        const pending = effect.kind === "pull" ? model.pull(id, context?.modelWaitMs) : issue(task)
        if (task.immediate) return pending
        const value = await pending
        const turns = handoff(context)
        for (let turn = 0; turn < turns; turn++) await undefined
        return task.complete ? task.complete(value) : value
      } catch (error) {
        if (!task.reject) throw error
        return task.reject(error)
      }
    } catch (error) { return handles.failed(id, error) }
  }
  return { perform, release() { port.checkpoint = undefined } }
}

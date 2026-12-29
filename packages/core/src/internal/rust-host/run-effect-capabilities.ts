import { effectReceipt } from "./run-effect-binding.ts"
import type { EffectLease as Handles } from "./run-leases.ts"
import type { HookContext } from "./run-engine-effects.ts"
import type { Completion, Effect, Control } from "./run-protocol.ts"
import { invokeTimedHook, issueCallback } from "./run-callbacks.ts"
import { inputSchemas, modelInput } from "./run-model-input.ts"
import { runUserInputEffect } from "./run-user-input-effect.ts"
import { ModelError } from "../../errors/model-error.ts"
import { ToolError } from "../../agent/tool/errors.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { messageOf } from "../../errors/thrown-value.ts"
import { safeErrorRecord } from "../../observation/index.ts"

type Task = { immediate: boolean; complete: ((value: unknown) => Completion) | undefined;
  reject: ((error: unknown) => Completion) | undefined }
const host = { invokeTimedHook, modelInput, inputSchemas, runUserInputEffect, ModelError, ToolError, deepFreeze,
  messageOf, safeErrorRecord }

function handoff(context?: HookContext) {
  return context?.handoff ?? 0
}

export function effectCapabilities(handles: Handles, issue: (task: Task) => Completion | Promise<Completion> =
  task => effectReceipt("issue", task)) {
  const { registry, request, signal, direct, model, work, observer, timers, loggerContext } = handles
  const port = { registry, request, signal, direct, model, work, observer, timers, loggerContext,
    checkpoint: undefined }
  function dispatch(effect: Exclude<Effect, Control>, task: Task, context?: HookContext) {
    switch (effect.kind) {
      case "pull": return model.pull(effect.id, context?.modelWaitMs)
      case "beforeStep":
      case "terminalHook":
      case "requestError":
      case "afterToolBatch": return issueCallback(handles, task, effect, context)
      default: return issue(task)
    }
  }
  async function perform(effect: Exclude<Effect, Control>, context?: HookContext): Promise<Completion> {
    const id = effect.id
    const task = { effect, id, context, snapshot: context?.snapshot, port, handles, host,
      immediate: false, complete: undefined, reject: undefined } as Task
    try {
      try {
        const pending = dispatch(effect, task, context)
        if (task.immediate) return pending as Completion
        const value = await pending
        const turns = handoff(context)
        for (let turn = 0; turn < turns; turn++) await undefined
        return task.complete ? task.complete(value) : value as Completion
      } catch (error) {
        if (!task.reject) throw error
        return task.reject(error)
      }
    } catch (error) { return handles.failed(id, error) }
  }
  return { perform, release() { port.checkpoint = undefined } }
}

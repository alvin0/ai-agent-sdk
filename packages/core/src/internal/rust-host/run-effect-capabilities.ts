import { checkpoint, type Checkpoint, type PendingCallback as Task } from "./run-checkpoint.ts"
import { immediate } from "./run-admit.ts"
import type { GenerateOptions } from "../../contract/index.ts"
import type { ModelRegistry } from "../../runtime/registry.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import type { EffectLease as Handles } from "./run-leases.ts"
import type { HookContext } from "./run-engine-effects.ts"
import type { Completion, Effect, Control } from "./run-protocol.ts"
import { issueCallback } from "./run-callbacks.ts"
import { inputSchemas, modelInput } from "./run-model-input.ts"
import { answerQuestion, runUserInputEffect } from "./run-user-input-effect.ts"
import { ModelError } from "../../errors/model-error.ts"
import { deepFreeze } from "../../primitives/index.ts"

type Question = Extract<Effect, { kind: "userInput" }>
type Operation = Exclude<Effect, Control> | Question
type Answer = Awaited<ReturnType<typeof runUserInputEffect>>
type QuestionHost = Handles & { fault: Parameters<typeof answerQuestion>[1] }

type Port = Pick<Handles, "direct" | "request" | "model" | "registry" | "signal"> & Checkpoint
type Request = Extract<Effect, { kind: "model" | "dispatchModel" }>

function deliverModel(port: Port, id: number, input: GenerateOptions, context?: HookContext) {
  return port.model.dispatch(id, input, context?.modelWaitMs, context?.step?.plan)
}

function dispatchModel(port: Port, effect: Request, context?: HookContext) {
  const { model, request, direct } = port
  if (effect.kind === "model") {
    return model.dispatch(effect.id, modelInput(request, effect, context?.modelTools, direct?.forcedSystem,
      direct?.trailingSchemas), context?.modelWaitMs, context?.step?.plan)
  }
  if (port.checkpoint?.id !== effect.request) throw new Error("Missing checkpointed model request")
  const { input } = port.checkpoint
  port.checkpoint = undefined
  return deliverModel(port, effect.id, input, context)
}

function resolveInput(port: Port, task: Task, id: number) {
  task.complete = value => {
    const info = value as Awaited<ReturnType<ModelRegistry["resolveModelInfo"]>>
    return { kind: "modelInputResolved", id, model: info.id, modalities: info.inputModalities }
  }
  return port.registry.resolveModelInfo(port.request.provider, port.request.model, port.signal)
}

function maintainRun(handles: Handles, task: Task, effect: Extract<Effect, { kind: "maintain" }>,
  context?: HookContext) {
  const { direct, model, observer, request } = handles
  const maintain = direct?.maintain
  if (!maintain) return effectReceipt<never>("maintain")
  task.complete = () => ({ kind: "maintenanceComplete", id: effect.id, failed: false })
  task.reject = () => ({ kind: "maintenanceComplete", id: effect.id, failed: true })
  const team = context?.modelTools
  const tools = team === undefined ? undefined : inputSchemas(request, team, direct.trailingSchemas)
  return maintain(effect.trigger, { context: model.invocationContextForProvider, observer,
    openScope: model.beginObservationScope, finishScope: model.takeObservationReceipt }, tools)
}

function openQuestion(handles: Handles, effect: Question) {
  const {direct, signal, work} = handles
    const ask = () => {
      deepFreeze(effect.request.questions)
      return runUserInputEffect(direct!.userInput!, effect.request, effect.timeoutMs, signal)
    }
    return work === undefined ? ask() : work.measure(effect.slot, "person", ask)
}

function handoff(context?: HookContext) {
  return context?.handoff ?? 0
}

export function effectCapabilities(handles: Handles) {
  const { registry, request, signal, direct, model } = handles
  const port: Port = { registry, request, signal, direct, model, checkpoint: undefined }
  let asked: Answer | Promise<Answer> | undefined
  function other(effect: Operation, task: Task) {
    switch (effect.kind) {
      case "userInput":
        task.immediate = true
        asked = openQuestion(handles, effect)
        return { kind: "userInputOpened", id: effect.id }
      case "userInputWait":
        task.complete = value => ({ kind: "userInputSettled", id: effect.id,
          answer: answerQuestion(value as Answer, (handles as QuestionHost).fault) })
        return asked
      case "renderToolError":
        task.immediate = true
        return immediate(effect, direct)
      case "listen":
        task.complete = () => ({ kind: "listened", id: effect.id })
        return direct?.listen?.()
      case "maintain": return maintainRun(handles, task, effect, task.context)
      case "resolveModelInput": return resolveInput(port, task, effect.id)
      case "rejectModelInput": throw new ModelError(effect.message, effect.code)
      default: return checkpoint(handles, effect, task, port)
    }
  }
  function dispatch(effect: Operation, task: Task, context?: HookContext) {
    switch (effect.kind) {
      case "model":
      case "dispatchModel": return dispatchModel(port, effect, context)
      case "pull": return model.pull(effect.id, context?.modelWaitMs)
      case "beforeStep":
      case "terminalHook":
      case "requestError":
      case "afterToolBatch": return issueCallback(handles, task, effect, context)
      default: return other(effect, task)
    }
  }
  async function perform(effect: Operation, context?: HookContext): Promise<Completion> {
    const id = effect.id
    const task = { context,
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

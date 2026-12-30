import { ModelRouteCode as routeCode, ModelSourceFacts as Fact } from "./run-guard-limits.ts"
import type { GenerateOptions } from "../../contract/index.ts"
import type { ModelInvocationContext } from "../../observation/report.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { modelIdentity, runTraceId, runSpanId } from "./run-entropy.ts"
import type { EffectLease } from "./run-leases.ts"
import { runEngineAdapter, transportRegistration } from "./run-engine-registry.ts"
import { adapterContext, directTiming, requestTool, type ModelPort } from "./run-engine-model.ts"
import { attachModel, runStamp, type Timing, type ReadPort, type ModelCompletion } from "./run-model-io.ts"
import { streamTransport } from "./run-model-transport.ts"
import { effectReceipt } from "./run-effect-binding.ts"

const routes = new Map<number, { key: string | undefined; action: number }>()

function choose(key: string | undefined, bits: number) {
  const prior = routes.get(bits)
  if (prior && prior.key === key) return prior.action
  const action = effectReceipt<number>("modelSource", key, bits)
  routes.set(bits, { key, action })
  return action
}

type Identity = ReturnType<typeof modelIdentity>
type Run = ReadPort & Pick<EffectLease, "registry" | "direct"> & {
  context: ModelInvocationContext | undefined
  signal: AbortSignal | undefined
  first: Identity | undefined
  lastRequest?: GenerateOptions
  dispatch: ModelPort["dispatch"]
  invocationContextForProvider: ModelPort["invocationContextForProvider"]
  dispatchFailure(id: number, timing: Timing, error: unknown): ModelCompletion
}
type Opening = {
  first: Identity | undefined
  controller: AbortController
  scope: ReturnType<typeof runAbortScope>
  input: GenerateOptions
  call: GenerateOptions
}

function source(run: Run, input: GenerateOptions, key: string | undefined) {
  let bits = Number(Boolean(input.model)) * Fact.named | Number(run.direct !== undefined) * Fact.direct
  let action = choose(key, bits)
  let adapter
  if (action === routeCode.lookupAdapter) {
    adapter = runEngineAdapter(run.registry, input.provider)
    bits |= Fact.checkedAdapter | (adapter ? Fact.adapter : 0)
    action = choose(key, bits)
  }
  if (action === routeCode.readContext) {
    const observed = run.context?.observation || run.context?.scope
    bits |= Fact.checkedContext | (observed ? Fact.observed : 0)
    action = choose(key, bits)
  }
  const first = run.first
  run.first = undefined
  let transport
  if (action === routeCode.lookupTransport) {
    transport = transportRegistration(run.registry, input.provider)
    action = choose(key, bits | Fact.checkedTransport | (transport ? Fact.transport : 0))
  }
  return { action, adapter, transport, first }
}

function startRegistry(run: Run, { controller, scope, input, call, first }: Opening) {
  const started = runStamp()
  const registry = run.registry
  const handle = registry.stream(call, run.invocationContextForProvider())
  const modelCallId = handle.modelCallId
  if (modelCallId == null) Object.assign(run, { pullWindow: undefined })
  const timing = { modelCallId: modelCallId ?? first?.modelCallId ?? runTraceId(), spanId: first?.spanId ?? runSpanId(),
    started }
  run.stream = attachModel(handle, controller, scope.dispose, { kind: "registry", handle, request: input,
    timing })
}

function transportContext(run: Run, timing: Timing) {
  const { context } = run
  return { ...context, correlation: { ...context?.correlation, parentSpanId: run.direct?.parentSpanId,
    spanId: timing.spanId, modelCallId: timing.modelCallId } } as ModelInvocationContext
}

function startDirect(run: Run, { controller, scope, call }: Opening,
  { adapter, transport, action }: ReturnType<typeof source>, timing: Timing) {
  const stream = action === routeCode.adapter
    ? adapter!.stream(call, adapterContext(run.context, run.direct?.parentSpanId, timing))
    : streamTransport(transport!, call, transportContext(run, timing), timing)
  run.stream = attachModel(stream, controller, scope.dispose, { kind: "direct", timing })
}

export function bindDispatch(state: object) {
  const run = state as Run
  run.dispatch = (id, input, ms, plan) => {
    const controller = new AbortController()
    const scope = runAbortScope(controller, run.signal)
    const call = { ...input, ...input.tools && { tools: input.tools.map(requestTool) }, signal: scope.signal }
    Object.assign(run, { openedModel: true, report: undefined, accountingStop: undefined, timing: undefined })
    // Accounting outlives the adapter cursor. Only the enclosing run can cancel the estimate.
    if (run.direct?.usagePolicy !== undefined) {
      run.lastRequest = run.signal ? { ...call, signal: run.signal } : input
    }
    const route = source(run, input, plan)
    const opening = { first: route.first, controller, scope, input, call }
    if (route.action === routeCode.registry) {
      try { startRegistry(run, opening) }
      catch (error) { scope.dispose(); throw error }
    } else {
      const timing = directTiming(route.first)
      try { startDirect(run, opening, route, timing) }
      catch (error) {
        scope.dispose()
        return run.dispatchFailure(id, timing, error)
      }
    }
    return run.pull(id, ms)
  }
}

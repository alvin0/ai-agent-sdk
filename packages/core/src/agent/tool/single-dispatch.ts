import { invokeSingleTool } from '../../internal/rust-host/single-tool-settlement.ts'
import type { ToolCallPosition, ToolDefinition, ToolExecutionResult } from './definition.ts'
import type { DispatchToolCallOptions, ToolCallRequest } from './pipeline-contract.ts'
import { serverFacts, describe, serverTool, serverException } from './single-selection.ts'
import { captureInterceptor } from '../../internal/rust-host/tool-capture.ts'
import { ToolError } from './errors.ts'
import { requireToolRuntime } from './rust-tool.ts'
import { execute } from '../../internal/rust-host/run-engine-tools.ts'
import { runAbortScope } from '../../internal/rust-host/run-abort-scope.ts'

type Configuration = Pick<DispatchToolCallOptions, 'catalog' | 'defaultTimeoutMs' | 'teardownTimeoutMs' | 'approvals' | 'interceptors'>
type Plan = {
  timeout: number | null; teardown: number; reason: string; name: string; indent: number
  pipelineFields: readonly (keyof ToolDefinition)[]
}
type Decision = { kind: 'throw' } | { kind: 'fatal'; message: string; code: string }
  | { kind: 'return'; result: ToolExecutionResult; attach: boolean; context: boolean }
type Dispatch = (options: DispatchToolCallOptions) => Promise<ToolExecutionResult>
const { stringify, parse } = JSON

// This capability accepts SDK-owned requests. Capture server configuration once.
// Dynamic policies always enter the complete pipeline before any callback runs.
export function installSingleDispatch(dispatch: Dispatch): void {
  Object.defineProperty(dispatch, Symbol.for('@alvin0/ai-agent-sdk/prepare-single-tool'), {
    value: (config: Configuration) => prepare(dispatch, config).invoke,
  })
  // The server supplies raw arguments and a parent signal. Rust chooses
  // the execution position and whether authorization requires the full pipeline.
  Object.defineProperty(dispatch, Symbol.for('@alvin0/ai-agent-sdk/prepare-server-tool'), {
    value(input: Configuration) {
      const { invoke, position } = prepare(dispatch, input)
      return (call: ToolCallRequest, signal: AbortSignal) => invoke(call, signal, position)
    },
  })
}

type ServerEffect = ToolCallPosition & ({ kind: 'pipeline' } | { kind: 'invoke'; plan: Plan })
function prepare(dispatch: Dispatch, input: Configuration) {
  const config = { ...input }
  if (config.interceptors) config.interceptors = config.interceptors.map(captureInterceptor)
  const runtime = requireToolRuntime() as unknown as { preparedToolDispatch(input: string): string }
  const send = (packet: object) => parse(runtime.preparedToolDispatch(stringify(packet))) as unknown
  const { catalog } = config
  const effect = send(serverFacts(config)) as ServerEffect
  const { turn, step } = effect
  const position = { turn, step }
  async function invokeCall(request: ToolCallRequest, signal: AbortSignal, position: ToolCallPosition): Promise<ToolExecutionResult> {
    const { callId, toolName, rawArguments } = request
    const call = { callId, toolName, rawArguments }
    const fallback = () => dispatch({ ...config, call, signal, position })
    if (effect.kind === 'pipeline') return fallback()
    const { plan } = effect
    const candidate = serverTool(catalog, call, signal, plan.pipelineFields)
    if (candidate.kind === 'pipeline') return fallback()
    const { tool, args } = candidate
    const timer = new AbortController()
    const scope = runAbortScope(timer, signal)
    const expire = () => timer.abort(new DOMException(plan.reason, plan.name))
    const deadline = plan.timeout === null ? undefined : setTimeout(expire, plan.timeout)
    if (typeof deadline === 'object') deadline.unref?.()
    try {
      // The ordinary pipeline authorizes before entering the user callback.
      await Promise.resolve()
      if (scope.signal.aborted) return fallback()
      const completion = await invokeSingleTool(() => execute({ call, tool, args }, position.turn, position.step,
        scope.signal, undefined, position, "caller"), scope.signal, plan.teardown)
      const reply = completion && 'reply' in completion ? completion.reply : undefined
      const decision = send({ kind: 'finish', timeout: plan.timeout, teardown: plan.teardown,
        expired: timer.signal.aborted, cancelled: signal.aborted, settled: completion !== undefined,
        contextLength: reply?.additionalContext?.length, outcome: describe(reply, plan.indent) }) as Decision
      switch (decision.kind) {
        case 'throw': throw serverException(completion)
        case 'fatal': throw ToolError.fatal(decision.message, decision.code, { cause: scope.signal.reason })
        case 'return': {
          const result = decision.result
          return { ...result, ...(decision.attach && { value: reply!.value }),
            ...(decision.context && { additionalContext: reply!.additionalContext! }) }
        }
      }
    } finally {
      clearTimeout(deadline)
      scope.dispose()
    }
  }
  return { invoke: invokeCall, position }
}

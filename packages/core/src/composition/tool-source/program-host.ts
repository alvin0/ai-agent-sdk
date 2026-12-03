import { History } from '../../agent/history/history.ts'
import { describe } from '../../agent/loop/program-support.ts'
import { scheduleToolCalls, type RunToolCallsOptions } from '../../agent/loop/schedule.ts'
import { fixedApprovalBroker } from '../../agent/tool/approval.ts'
import { captureToolDefinitions } from '../../agent/tool/capture.ts'
import type { ToolDefinition, ToolRunContext } from '../../agent/tool/definition.ts'
import { ToolError } from '../../agent/tool/errors.ts'
import { captureProgramGrants, type ExperimentalProgramGrant } from '../../agent/tool/nested.ts'
import { grantSizeError, resolveGrant } from '../../agent/tool/program-grant.ts'
import { ProgramResultStore } from '../../agent/tool/program-results.ts'
import { ToolRegistry } from '../../agent/tool/registry.ts'
import { createSpanId, createTraceId } from '../../agent/trace/trace.ts'
import { CLOSED_RUNTIME_LOGGER } from '../../logging/types.ts'
import { captureToolSources } from './definition.ts'
import { snapshotToolSources } from './snapshot.ts'
import type { ToolSource } from './types.ts'

export interface ExperimentalProgramHostOptions extends Pick<RunToolCallsOptions,
  'logger' | 'approvals' | 'interceptors' | 'checkpoint'> {
  readonly tools?: readonly ToolDefinition[]
  readonly toolSources?: readonly ToolSource[]
  readonly allow: ExperimentalProgramGrant['allow']
  readonly maxCalls: number
}

/** Run a host-issued program call with the same grant and scheduler used for an agent round. */
export function experimentalCreateProgramHost(program: ToolDefinition, options: ExperimentalProgramHostOptions) {
  const { name } = program
  const programs = captureProgramGrants([{ tool: name, allow: options.allow, maxCalls: options.maxCalls }])
  const grant = programs.get(name)!
  const local = captureToolDefinitions([program, ...options.tools ?? []])
  const sources = captureToolSources(options.toolSources)
  const { logger = CLOSED_RUNTIME_LOGGER, approvals = fixedApprovalBroker('deny'), checkpoint } = options
  const interceptors = Object.freeze([...(options.interceptors ?? [])])
  function catalog(signal: AbortSignal) {
    const registry = new ToolRegistry()
    for (const tool of local) registry.register(tool)
    const snapshot = snapshotToolSources(sources, signal, logger, registry.names())
    for (const tool of snapshot.tools) registry.register(tool)
    return registry
  }
  function descriptors(tools: ToolRegistry) {
    const granted = resolveGrant(grant, tools, new Set(programs.keys()))
    const error = grantSizeError(granted)
    if (error) throw ToolError.respondToModel(error.message, error.code)
    return [...granted.values()].flatMap(tool => tool ? [describe(tool)] : [])
  }
  async function run(tools: ToolRegistry, args: unknown, context: ToolRunContext) {
    const programResults = new ProgramResultStore()
    try {
      const traceId = createTraceId()
      const outcome = await scheduleToolCalls({
        calls: [{ callId: context.callId, toolName: name, rawArguments: JSON.stringify(args) }],
        catalog: tools, position: { turn: context.turn, step: context.step, runId: traceId },
        signal: context.signal, history: new History(),
        parentTrace: { traceId, spanId: createSpanId(), parentSpanId: null },
        publicErrorsOnly: true, logger, approvals, interceptors, ...checkpoint === undefined ? {} : { checkpoint },
      }, { programs, programResults, admissionLimit: 1 + grant.maxCalls })
      return outcome.results[0]!
    } finally { programResults.close() }
  }
  return {
    descriptors() {
      const discovery = new AbortController()
      try { return descriptors(catalog(discovery.signal)) } finally { discovery.abort() }
    },
    run: (args: unknown, context: ToolRunContext) => run(catalog(context.signal), args, context),
    snapshot(signal: AbortSignal) {
      const tools = catalog(signal)
      return {
        descriptors: () => descriptors(tools),
        run: (args: unknown, context: ToolRunContext) => run(tools, args, context),
      }
    },
  }
}

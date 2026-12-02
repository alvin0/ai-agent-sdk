import { ToolError } from '@alvin0/ai-agent-sdk-core/agent'
import type { JsonValue } from '@alvin0/ai-agent-sdk-core/tools'
import type { CodeModeBridge, CodeModeLimits, CodeModeRunResult } from './types.ts'

type Count = { name: string; calls: number; failed: number }
const bytes = (text: string) => new TextEncoder().encode(text).length

export function countedBridge(port: CodeModeBridge) {
  const counts = new Map<string, Count>()
  const bridge: CodeModeBridge = {
    load: handle => port.load(handle),
    async call(name, args, options) {
      const count = counts.get(name) ?? { name, calls: 0, failed: 0 }
      counts.set(name, count)
      count.calls++
      try {
        const result = await port.call(name, args, options)
        if (!result.ok) count.failed++
        return result
      } catch (error) {
        count.failed++
        throw error
      }
    },
  }
  return { bridge, counts }
}

function boundedLogs(run: CodeModeRunResult, limit: number) {
  const logs: string[] = []
  const dropped = { entries: 0, bytes: 0, ...run.logsDropped }
  let room = limit
  for (const entry of run.logs) {
    const size = bytes(entry)
    if (Math.max(1, size) <= room) {
      logs.push(entry)
      room -= Math.max(1, size)
    } else {
      dropped.entries++
      dropped.bytes += size
    }
  }
  return { ...logs.length ? { logs } : {}, ...dropped.entries ? { logsDropped: dropped } : {} }
}

type ProgramOutput = {
  toolsUsed: Count[]
  logs?: string[]
  logsDropped?: { entries: number; bytes: number }
  result?: JsonValue
  error?: { code: string; message: string }
}

/**
 * A failed program is still a failed tool call, so hosts, traces and providers see `isError`.
 * The diagnostics ride in the message because a respond-to-model error carries only text.
 */
export function programFailure({ error, ...diagnostics }: ProgramOutput): ToolError {
  const { code, message } = error!
  const debug = diagnostics.toolsUsed.length > 0 || diagnostics.logs !== undefined
    || diagnostics.logsDropped !== undefined
  return ToolError.respondToModel(debug ? message + '\n' + JSON.stringify(diagnostics) : message, code)
}

export function programOutput(run: CodeModeRunResult, limits: CodeModeLimits, toolsUsed: Count[]): ProgramOutput {
  const diagnostics = { toolsUsed, ...boundedLogs(run, limits.maxLogBytes) }
  if (run.error) {
    const { code, message } = run.error
    return { ...diagnostics, error: { code, message } }
  }
  if (run.result === undefined) {
    return { ...diagnostics, error: { code: 'PROGRAM_NO_RESULT', message: 'End with return <json>' } }
  }
  if (bytes(JSON.stringify(run.result)) > limits.maxResultBytes) {
    return { ...diagnostics, error: { code: 'PROGRAM_RESULT_TOO_LARGE',
      message: `the result exceeds ${String(limits.maxResultBytes)} bytes` } }
  }
  return { ...diagnostics, result: run.result }
}

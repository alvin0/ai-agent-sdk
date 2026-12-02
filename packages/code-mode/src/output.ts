import { ToolError } from '@alvin0/ai-agent-sdk-core/agent'
import type { JsonValue } from '@alvin0/ai-agent-sdk-core/tools'
import type { CodeModeBridge, CodeModeLimits, CodeModeRunResult } from './types.ts'

const denied = Symbol('not-granted')
const overflow = Symbol('other-granted')
type UsageKey = string | typeof denied | typeof overflow
type Count = ({ name: string } | { bucket: 'not-granted' | 'other-granted' }) & { calls: number; failed: number }

function usageRow(key: UsageKey): Count {
  if (typeof key === 'string') return { name: key, calls: 0, failed: 0 }
  return { bucket: key === denied ? 'not-granted' : 'other-granted', calls: 0, failed: 0 }
}
const bytes = (text: string) => new TextEncoder().encode(text).length

const MAX_USAGE_ENTRIES = 128

export function countedBridge(port: CodeModeBridge, catalog: readonly { readonly name: string }[]) {
  const granted = new Set(catalog.map(tool => tool.name))
  const named = new Set<string>()
  function usageName(name: string): UsageKey {
    if (!granted.has(name)) return denied
    if (named.has(name)) return name
    if (named.size >= MAX_USAGE_ENTRIES - 2) return overflow
    named.add(name)
    return name
  }
  const counts = new Map<UsageKey, Count>()
  const bridge: CodeModeBridge = {
    load: handle => port.load(handle),
    async call(name, args, options) {
      const key = usageName(name)
      const count = counts.get(key) ?? usageRow(key)
      counts.set(key, count)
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
  return ToolError.respondToModel(message + '\n' + JSON.stringify(diagnostics), code)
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

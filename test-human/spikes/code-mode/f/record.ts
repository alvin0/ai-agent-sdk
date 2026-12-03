import { appendFileSync, mkdirSync } from 'node:fs'
import type { RuntimeAgentResponse } from '@alvin0/ai-agent-sdk-core'

export const dir = process.env.W3_OUT ??
  'artifacts/spikes/code-mode-f-' + new Date().toISOString().replace(/[:.]/gu, '-')
mkdirSync(dir, { recursive: true })
console.log(dir)
export function log(id: string, kind: string, value: unknown) {
  appendFileSync(dir + '/' + id + '.jsonl', JSON.stringify({ time: Date.now(), kind, value }) + '\n')
}
export function rounds(id: string, report: RuntimeAgentResponse['report']) {
  for (const [i, call] of report.modelCalls.entries()) {
    const u = call.reported
    log(id, 'tokens', { round: i + 1, uncached: u.inputTokens ?? null, cached: u.cacheReadTokens ?? null,
      output: u.outputTokens ?? null, total: u.totalTokens ?? null })
  }
}

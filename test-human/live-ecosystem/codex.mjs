import { fileCodexCredentialStore } from '@alvin0/ai-agent-sdk-auth-node/codex'
import { createAgentRuntime } from '@alvin0/ai-agent-sdk-core'
import { codexPlugin } from '@alvin0/ai-agent-sdk-provider-codex'

export const model = 'gpt-6-luna'
export const runtimeLimits = { maxSteps: 6, maxToolCalls: 4, maxTotalTokens: 15_000 }

export function createCodexRuntime() {
  const authStore = fileCodexCredentialStore(undefined, { cwd: process.cwd(), env: process.env })
  return createAgentRuntime({
    providers: [codexPlugin({ authStore, defaultModel: model, requestTimeoutMs: 25_000, streamIdleTimeoutMs: 15_000 })],
    closeTimeoutMs: 3_000,
  })
}

export async function collect(handle) {
  const outcome = handle.result.then(result => ({ result }), error => ({ error }))
  const completedTools = []
  let deltas = 0
  for await (const event of handle) {
    if (event.type === 'assistant-delta') deltas++
    if (event.type === 'tool-result' && event.status === 'completed') completedTools.push(event.name)
  }
  return { ...await outcome, completedTools, deltas }
}

export function recordFailure(phase, error) {
  const code = typeof error?.code === 'string' && /^[A-Za-z0-9_-]+$/.test(error.code)
    ? error.code : error?.name
  console.error(JSON.stringify({ phase, model, status: 'failed', code }))
  process.exitCode = 1
}

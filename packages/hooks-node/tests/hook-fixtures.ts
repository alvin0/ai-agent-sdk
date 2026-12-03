import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type { HookInput } from '@alvin0/ai-agent-sdk-core/agent'
import { afterEach, beforeEach, vi } from 'vitest'

export let projectDir: string
export const signal = new AbortController().signal
export const start = { hookEventName: 'SessionStart', source: 'startup', signal } as const
export const preTool: HookInput<'PreToolUse'> = {
  hookEventName: 'PreToolUse', conversationId: 'session-1', runId: 'run-1', turn: 1,
  toolName: 'Shell', toolCallId: 'call-1' as HookInput<'PreToolUse'>['toolCallId'],
  rawArguments: '{"customKey":42}', args: { customKey: 42 }, signal,
}

export function useProjectFixture(): void {
  beforeEach(() => { projectDir = mkdtempSync(join(tmpdir(), 'sdk hooks ')) })
  afterEach(() => {
    vi.unstubAllEnvs()
    rmSync(projectDir, { recursive: true, force: true })
  })
}

export function script(source: string): string {
  const path = join(projectDir, 'fixture.mjs')
  writeFileSync(path, source)
  return path
}

export function command(source: string) {
  return { projectDir, command: process.execPath, args: [script(source)] }
}

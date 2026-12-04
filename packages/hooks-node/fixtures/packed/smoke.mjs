import assert from 'node:assert/strict'
import { mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { commandHook } from '@alvin0/ai-agent-sdk-hooks-node'

const start = { hookEventName: 'SessionStart', source: 'startup', signal: new AbortController().signal }
const handler = commandHook({
  command: process.execPath,
  args: ['-e', 'process.stdout.write("packed hook context")'],
})
assert.deepEqual(await handler(start), { additionalContext: 'packed hook context' })

if (process.platform === 'win32') {
  const projectDir = await mkdtemp(join(tmpdir(), 'sdk packed hooks '))
  try {
    const batch = join(projectDir, 'check.cmd')
    await writeFile(batch, '@echo off\r\necho Batch refused 1>&2\r\nexit /b 2\r\n')
    const runBatch = commandHook({ projectDir, command: 'call check.cmd', shell: true })
    assert.deepEqual(await runBatch({
      hookEventName: 'PreToolUse', conversationId: 'fixture-session', runId: 'fixture-run',
      turn: 1, toolName: 'Fixture', toolCallId: 'fixture-call', rawArguments: '{}', args: {}, signal: start.signal,
    }), { decision: 'deny', reason: 'Batch refused' })

    const writeQuoted = commandHook({ projectDir, shell: 'powershell',
      command: `[Console]::WriteLine('Snow \u96ea "quoted text"')` })
    assert.deepEqual(await writeQuoted(start), { additionalContext: 'Snow \u96ea "quoted text"' })

    const program = join(projectDir, 'stdin.mjs')
    await writeFile(program, `
      import { readFileSync } from 'node:fs'
      const { source } = JSON.parse(readFileSync(0, 'utf8'))
      console.log(JSON.stringify({ systemMessage: source }))
    `)
    const executable = process.execPath.replaceAll("'", "''")
    const forward = commandHook({ projectDir, shell: 'powershell', command: `& '${executable}' './stdin.mjs'` })
    assert.deepEqual(await forward(start), { systemMessage: 'startup' })
    console.log('windows-hooks:pass')
  } finally {
    await rm(projectDir, { recursive: true, force: true })
  }
}

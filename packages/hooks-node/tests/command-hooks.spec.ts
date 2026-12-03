import { existsSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import type { HookInput } from '@alvin0/ai-agent-sdk-core/agent'
import { describe, expect, it, vi } from 'vitest'
import { commandHook, HookHandlerError } from '../src/index.ts'
import { command, preTool, projectDir, script, signal, start, useProjectFixture } from './hook-fixtures.ts'

useProjectFixture()

const itWindows = it.skipIf(process.platform !== 'win32')

describe('command hooks', () => {
  it('writes one wire object and adapts common and tool-specific output', async () => {
    const diagnostic = vi.fn()
    const hook = commandHook<'PreToolUse'>({ ...command(`
      import { readFileSync } from 'node:fs'
      const data = JSON.parse(readFileSync(0, 'utf8'))
      console.log(JSON.stringify({
        continue: false, stopReason: 'pause',
        systemMessage: JSON.stringify({ data, directory: process.env.HOOK_PROJECT_DIR }),
        extra: true,
        hookSpecificOutput: { hookEventName: 'PreToolUse', permissionDecision: 'ask',
          permissionDecisionReason: 'check', updatedInput: { changed: 1 }, additionalContext: 'take care', extra: 3 }
      }))
    `), onDiagnostic: diagnostic })
    const output = await hook(preTool)
    expect(output).toMatchObject({ continue: false, stopReason: 'pause', decision: 'ask', reason: 'check',
      updatedArgs: { changed: 1 }, additionalContext: 'take care' })
    expect(JSON.parse(output?.systemMessage ?? '{}')).toEqual({
      data: { hook_event_name: 'PreToolUse', session_id: 'session-1', run_id: 'run-1', turn: 1, cwd: projectDir,
        tool_name: 'Shell', tool_input: { customKey: 42 }, raw_arguments: '{"customKey":42}', tool_use_id: 'call-1' },
      directory: projectDir,
    })
    expect(diagnostic.mock.calls.map(([item]) => item.key)).toEqual(['extra', 'hookSpecificOutput.extra'])
  })

  it('maps exit 2 even when stdout allows and uses the event decision', async () => {
    const hook = commandHook(command(`
      console.log('{"decision":"approve"}')
      console.error('blocked')
      process.exitCode = 2
    `))
    await expect(hook(preTool)).resolves.toEqual({ decision: 'deny', reason: 'blocked' })
    await expect(hook(start)).resolves.toEqual({ systemMessage: 'blocked' })
    await expect(hook({
      hookEventName: 'Stop', lastAssistantMessage: 'done', reason: { kind: 'completed' }, stopHookActive: false, signal,
    })).resolves.toEqual({ decision: 'block', reason: 'blocked' })
  })

  it('honors exit 2 from a child that closes stdin without reading a large payload', async () => {
    const hook = commandHook(command("process.exit(2)"))
    await expect(hook({ ...preTool, args: { payload: 'x'.repeat(2 * 1024 * 1024) } }))
      .resolves.toEqual({ decision: 'deny', reason: '' })
  })

  it('keeps an explicit exit 2 verdict when stdout exceeds the capture limit', async () => {
    const hook = commandHook({ ...command(`
      process.stdout.write('{"decision":"approve"}' + ' '.repeat(100_000))
      console.error('blocked')
      process.exitCode = 2
    `), maxOutputBytes: 64 })
    await expect(hook(preTool)).resolves.toEqual({ decision: 'deny', reason: 'blocked' })
  })

  it('keeps only complete UTF-8 characters in a capped exit 2 reason', async () => {
    const hook = commandHook({ ...command(`
      process.stderr.write('denied\u00e9\u{1f680}')
      process.exitCode = 2
    `), maxOutputBytes: 10 })
    await expect(hook(preTool)).resolves.toEqual({ decision: 'deny', reason: 'denied\u00e9' })
  })

  it('rejects oversized stdout even if the retained prefix is valid JSON', async () => {
    const hook = commandHook({ ...command(`
      process.stdout.write('{}' + ' '.repeat(100_000))
    `), maxOutputBytes: 2 })
    await expect(hook(start)).rejects.toThrow(/stdout exceeded 2 bytes/)
  })

  it('accepts JSON with CRLF and a multibyte character at the exact byte cap', async () => {
    const stdout = '{"systemMessage":"\u{1f680}"}\r\n  '
    const hook = commandHook({ ...command(`process.stdout.write(${JSON.stringify(stdout)})`),
      maxOutputBytes: Buffer.byteLength(stdout) })
    await expect(hook(start)).resolves.toEqual({ systemMessage: '\u{1f680}' })
  })

  it('does not spawn for a pre-aborted signal', async () => {
    const hook = commandHook(command(`
      import { writeFileSync } from 'node:fs'
      writeFileSync('spawned', 'yes')
    `))
    await expect(hook({ ...start, signal: AbortSignal.abort('cancelled') }))
      .rejects.toMatchObject({ name: 'HookHandlerError', cause: 'cancelled' })
    expect(existsSync(join(projectDir, 'spawned'))).toBe(false)
  })

  it('decodes UTF-8 JSON with a BOM and round-trips non-ASCII stdin', async () => {
    const hook = commandHook(command(`
      import { readFileSync } from 'node:fs'
      const { tool_input } = JSON.parse(readFileSync(0, 'utf8'))
      console.log('\uFEFF' + JSON.stringify({ systemMessage: tool_input.text }))
    `))
    await expect(hook({ ...preTool, args: { text: 'tiếng Việt 🎟' } }))
      .resolves.toEqual({ systemMessage: 'tiếng Việt 🎟' })
  })

  it('inherits parent variables and sets the project directory with Windows case-insensitivity', async () => {
    vi.stubEnv('HOOK_TEST_PARENT', 'inherited')
    vi.stubEnv('Hook_Project_Dir', 'stale')
    const hook = commandHook(command(`
      console.log(JSON.stringify({ systemMessage: process.env.HOOK_TEST_PARENT + ':' + process.env.HOOK_PROJECT_DIR }))
    `))
    await expect(hook(start)).resolves.toEqual({ systemMessage: 'inherited:' + projectDir })
  })

  it.each(['PreToolUse', 'PermissionRequest'] as const)('keeps a block decision over allow in %s', async event => {
    const hook = commandHook(command(`
      console.log(JSON.stringify({ decision: 'block', reason: 'blocked', hookSpecificOutput: {
        hookEventName: '${event}', permissionDecision: 'allow', decision: { behavior: 'allow' }
      } }))
    `))
    await expect(hook({ ...preTool, hookEventName: event })).resolves.toEqual({ decision: 'deny', reason: 'blocked' })
  })

  it('maps a permission abort and preserves it over a conflicting allow', async () => {
    const input = { ...preTool, hookEventName: 'PermissionRequest' } as const
    const abort = commandHook(command(`
      console.log(JSON.stringify({ hookSpecificOutput: {
        hookEventName: 'PermissionRequest', decision: { behavior: 'abort', message: 'cancelled' }
      } }))
    `))
    await expect(abort(input)).resolves.toEqual({ decision: 'abort', reason: 'cancelled' })
    const conflict = commandHook(command(`
      console.log(JSON.stringify({ decision: 'abort', reason: 'cancelled', hookSpecificOutput: {
        hookEventName: 'PermissionRequest', decision: { behavior: 'allow', updatedInput: { allowed: true } }
      } }))
    `))
    await expect(conflict(input)).resolves.toEqual({ decision: 'abort', reason: 'cancelled' })
  })

  it('preserves a top-level ask over a conflicting PreToolUse allow', async () => {
    const hook = commandHook(command(`
      console.log(JSON.stringify({ decision: 'ask', reason: 'confirm first', hookSpecificOutput: {
        hookEventName: 'PreToolUse', permissionDecision: 'allow', permissionDecisionReason: 'approved'
      } }))
    `))
    await expect(hook(preTool)).resolves.toEqual({ decision: 'ask', reason: 'confirm first' })
  })

  it('diagnoses fields that belong to a different hook event', async () => {
    const onDiagnostic = vi.fn()
    const hook = commandHook({ ...command(`
      console.log(JSON.stringify({ hookSpecificOutput: {
        hookEventName: 'SessionStart', additionalContext: 'ready', customInstructions: 'misplaced'
      } }))
    `), onDiagnostic })
    await expect(hook(start)).resolves.toEqual({ additionalContext: 'ready' })
    expect(onDiagnostic).toHaveBeenCalledWith(expect.objectContaining({ key: 'hookSpecificOutput.customInstructions' }))
  })

  it('accepts the Claude Code suppressOutput field as a no-op', async () => {
    const onDiagnostic = vi.fn()
    const hook = commandHook({
      ...command('console.log(JSON.stringify({ suppressOutput: true, systemMessage: "ready" }))'), onDiagnostic,
    })
    await expect(hook(start)).resolves.toEqual({ systemMessage: 'ready' })
    expect(onDiagnostic).not.toHaveBeenCalled()
  })

  it('treats a model-switch confirmation request as a denial', async () => {
    const hook = commandHook(command(`
      console.log(JSON.stringify({ hookSpecificOutput: {
        hookEventName: 'PreModelSwitch', permissionDecision: 'ask', permissionDecisionReason: 'confirmation required'
      } }))
    `))
    await expect(hook({ hookEventName: 'PreModelSwitch', toModel: 'fixture', signal }))
      .resolves.toEqual({ decision: 'deny', reason: 'confirmation required' })
  })

  it('consumes only a single JSON object and treats remaining stdout by event', async () => {
    const plain = commandHook(command("console.log('one context line')"))
    await expect(plain(start)).resolves.toEqual({ additionalContext: 'one context line' })
    await expect(plain({ hookEventName: 'PreCompact', trigger: 'manual', signal }))
      .resolves.toEqual({ customInstructions: 'one context line' })
    await expect(plain(preTool)).resolves.toBeUndefined()
    const two = commandHook(command("console.log('{}'); console.log('{}')"))
    await expect(two(start)).resolves.toEqual({ additionalContext: '{}\n{}' })
    const mismatch = commandHook(command("console.log('{\"hookSpecificOutput\":{\"hookEventName\":\"Stop\"}}')"))
    await expect(mismatch(start)).rejects.toThrow(/must match SessionStart/)
  })

  it.each(['', '[]', '42'] as const)('treats non-object command stdout %j as plain text', async stdout => {
    const hook = commandHook(command(`process.stdout.write(${JSON.stringify(stdout)})`))
    await expect(hook(start)).resolves.toEqual(stdout ? { additionalContext: stdout } : undefined)
  })

  it.each(['approve', 'block'] as const)('maps deprecated PreToolUse decision %s', async decision => {
    const hook = commandHook<'PreToolUse'>(command(
      `console.log(JSON.stringify({ decision: '${decision}', reason: 'legacy' }))`,
    ))
    const expected = decision === 'approve' ? 'allow' : 'deny'
    await expect(hook(preTool)).resolves.toEqual({ decision: expected, reason: 'legacy' })
  })

  it('maps permission allow with updated arguments and a PostToolUse replacement', async () => {
    const approve = commandHook(command(`
      console.log(JSON.stringify({ hookSpecificOutput: { hookEventName: 'PermissionRequest',
        decision: { behavior: 'allow', updatedInput: { x: 1 }, message: 'approved' } } }))
    `))
    await expect(approve({ ...preTool, hookEventName: 'PermissionRequest' })).resolves.toEqual({
      decision: 'allow', reason: 'approved', updatedArgs: { x: 1 },
    })
    const replace = commandHook(command(`
      console.log(JSON.stringify({ hookSpecificOutput: { hookEventName: 'PostToolUse', updatedToolOutput: { x: 1 } } }))
    `))
    const result: HookInput<'PostToolUse'>['result'] = {
      content: [{ type: 'text', text: 'original' }], isError: false, value: 'original',
    }
    await expect(replace({ ...preTool, hookEventName: 'PostToolUse', result })).resolves.toEqual({
      updatedResult: [{ type: 'text', text: '{"x":1}' }],
    })
  })

  it('reports exit 1 and spawn errors as handler failures', async () => {
    const hook = commandHook(command("console.error('fixture error'); process.exitCode = 1"))
    await expect(hook(start)).rejects.toThrow(/code 1: fixture error/)
    const missing = commandHook({ command: join(projectDir, 'missing.exe') })
    await expect(missing(start)).rejects.toBeInstanceOf(HookHandlerError)
  })

  it.each(['stdout', 'stderr'] as const)('caps %s', async stream => {
    const hook = commandHook({ ...command(`process.${stream}.write('x'.repeat(100_000))`), maxOutputBytes: 512 })
    await expect(hook(start)).rejects.toThrow(new RegExp(stream + ' exceeded 512 bytes'))
  })

  it.each(['timeout', 'abort'] as const)('kills descendants on %s', async cause => {
    const parent = command(`
      import { spawn } from 'node:child_process'
      const grandchild = "const fs = require('node:fs'); fs.writeFileSync('spawned', 'yes'); "
        + "setTimeout(() => fs.writeFileSync('survivor', 'bad'), 4500)"
      spawn(process.execPath, ['-e', grandchild], { stdio: 'ignore' })
      setInterval(() => {}, 1000)
    `)
    const controller = new AbortController()
    const hook = commandHook({ ...parent, timeoutMs: cause === 'timeout' ? 3500 : 9000 })
    const message = cause === 'timeout' ? /timed out/ : /aborted/
    const outcome = hook({ ...start, signal: controller.signal }).catch((error: unknown) => error)
    try {
      await vi.waitFor(() => expect(existsSync(join(projectDir, 'spawned'))).toBe(true), { timeout: 5000 })
      if (cause === 'abort') controller.abort()
      const error = await outcome
      expect(error).toBeInstanceOf(HookHandlerError)
      expect((error as Error).message).toMatch(message)
      await delay(4650)
      expect(existsSync(join(projectDir, 'survivor'))).toBe(false)
    } finally {
      controller.abort()
      await outcome
    }
  }, 15_000)

  it('runs a native command through a shell with spaced paths and UTF-8 output', async () => {
    const program = script("console.log('tiếng Việt 🎟')")
    const shell = process.platform === 'win32' ? 'powershell' : 'bash'
    const shellCommand = (shell === 'powershell' ? '& ' : '') + `"${process.execPath}" "${program}"`
    const hook = commandHook({ projectDir, command: shellCommand, shell })
    await expect(hook(start)).resolves.toEqual({ additionalContext: 'tiếng Việt 🎟' })
  })

  itWindows('runs a Windows batch hook in the platform shell', async () => {
    const cmd = join(projectDir, 'check.cmd')
    writeFileSync(cmd, '@echo off\r\necho Batch refused 1>&2\r\nexit /b 2\r\n')
    const hook = commandHook({ projectDir, command: `call "${cmd}"`, shell: true })
    await expect(hook(preTool)).resolves.toEqual({
      decision: 'deny', reason: 'Batch refused',
    })
  })

  itWindows('preserves double quotes in PowerShell string literals', async () => {
    const hook = commandHook({ projectDir, shell: 'powershell',
      command: `[Console]::WriteLine('Snow \u96ea "quoted text"')` })
    await expect(hook(start)).resolves.toEqual({ additionalContext: 'Snow \u96ea "quoted text"' })
  })

  itWindows('delivers the wire payload through PowerShell to a native command', async () => {
    const program = script(`
      import { readFileSync } from 'node:fs'
      const { source } = JSON.parse(readFileSync(0, 'utf8'))
      console.log(JSON.stringify({ systemMessage: source }))
    `)
    const hook = commandHook({ projectDir, shell: 'powershell', command: `& "${process.execPath}" "${program}"` })
    await expect(hook(start)).resolves.toEqual({ systemMessage: 'startup' })
  })
})

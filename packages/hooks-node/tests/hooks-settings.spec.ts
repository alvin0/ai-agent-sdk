import { mkdirSync, realpathSync, writeFileSync } from 'node:fs'
import { isAbsolute, join, relative } from 'node:path'
import { describe, expect, it, vi } from 'vitest'
import { loadHooksSettings } from '../src/index.ts'
import { preTool, projectDir, script, start, useProjectFixture } from './hook-fixtures.ts'

useProjectFixture()

describe('settings loader', () => {
  it('resolves relative direct commands from the project directory', async ({ skip }) => {
    const executable = relative(realpathSync(projectDir), process.execPath)
    if (isAbsolute(executable)) skip()
    const program = script('console.log(JSON.stringify({ systemMessage: "ready" }))')
    writeFileSync(join(projectDir, 'settings.json'), JSON.stringify({ hooks: {
      SessionStart: [{ hooks: [{ type: 'command', command: executable, args: [relative(projectDir, program)] }] }],
    } }))
    const settings = loadHooksSettings({ projectDir, files: ['settings.json'] })
    await expect(settings.SessionStart?.[0]?.handler(start)).resolves.toEqual({ systemMessage: 'ready' })
  })

  it('expands explicit paths and passes shell project directories as data', async () => {
    const cwd = join(projectDir, 'path $HOOK_TEST_SECRET')
    mkdirSync(cwd)
    vi.stubEnv('HOOK_TEST_SECRET', 'unexpected')
    const shell = process.platform === 'win32' ? 'powershell' : 'bash'
    const executable = (shell === 'powershell' ? '& ' : '') + `"${process.execPath}"`
    const command = executable + ' "./check.mjs" "${HOOK_PROJECT_DIR}"'
    writeFileSync(join(cwd, 'check.mjs'), 'console.log(JSON.stringify({ systemMessage: process.argv[2] }))')
    writeFileSync(join(cwd, 'settings.json'), '\uFEFF' + JSON.stringify({ hooks: {
      SessionStart: [{ hooks: [{ type: 'command', shell, command }] }],
    } }))
    const settings = loadHooksSettings({ projectDir: cwd, files: ['${HOOK_PROJECT_DIR}/settings.json'] })
    await expect(settings.SessionStart?.[0]?.handler(start)).resolves.toEqual({ systemMessage: cwd })
  })

  it('deduplicates equivalent HTTP deliveries while keeping distinct async policies', () => {
    const handler = { type: 'http', url: 'http://localhost:8123/' }
    writeFileSync(join(projectDir, 'settings.json'), JSON.stringify({ hooks: {
      SessionStart: [{ hooks: [
        handler, { ...handler, url: handler.url + '#extra', headers: { 'Content-Type': 'text/plain' } },
        { ...handler, async: true },
      ] }],
    } }))
    const settings = loadHooksSettings({ projectDir, files: ['settings.json'] })
    expect(settings.SessionStart?.map(registration => registration.async)).toEqual([false, true])
  })
  it('loads only explicit files, expands the project path, normalizes matchers and deduplicates', async () => {
    const diagnostic = vi.fn()
    const program = script("console.log(JSON.stringify({ systemMessage: process.argv[2] }))")
    const shell = process.platform === 'win32' ? 'powershell' : 'bash'
    const executable = (shell === 'powershell' ? '& ' : '') + `"${process.execPath}"`
    const command = executable + ` "${program}" "` + '${HOOK_PROJECT_DIR}"'
    const handler = { type: 'command', shell, command, timeout: 3, async: true, onFailure: 'block' }
    writeFileSync(join(projectDir, 'first.json'), JSON.stringify({ hooks: {
      PreToolUse: [{ matcher: 'Bash, Edit|Bash', hooks: [handler] }, { matcher: '^mcp__', hooks: [handler] },
        { matcher: '[', hooks: [handler] }], Notification: [{ hooks: [{ type: 'prompt' }] }], Unknown: [],
    } }))
    writeFileSync(join(projectDir, 'second.json'), JSON.stringify({ hooks: {
      PreToolUse: [{ matcher: 'Edit|Bash', hooks: [handler] }],
      SessionStart: [{ hooks: [{ type: 'http', url: 'http://127.0.0.1:1' }] }],
    } }))
    const config = loadHooksSettings({ projectDir, files: ['first.json', 'second.json'], onDiagnostic: diagnostic })
    expect(config.PreToolUse).toHaveLength(2)
    expect(config.PreToolUse?.[0]).toMatchObject({
      matcher: 'Bash|Edit', timeoutMs: 3000, async: true, onFailure: 'block',
    })
    expect(config.PreToolUse?.[1]?.matcher).toEqual(/^mcp__/)
    expect(config.SessionStart).toHaveLength(1)
    expect(diagnostic.mock.calls.map(([item]) => item.event).sort()).toEqual(['Notification', 'PreToolUse', 'Unknown'])
    await expect(config.PreToolUse?.[0]?.handler(preTool)).resolves.toEqual({ systemMessage: projectDir })
    expect(loadHooksSettings({ projectDir, files: [] })).toEqual({})
    writeFileSync(join(projectDir, 'disabled.json'), '{"disableAllHooks":true}')
    expect(loadHooksSettings({ projectDir, files: ['first.json', 'disabled.json'] })).toEqual({})
  })
})

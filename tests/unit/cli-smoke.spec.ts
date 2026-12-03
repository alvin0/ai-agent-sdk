import { execFile } from 'node:child_process'
import { access, cp, mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { promisify } from 'node:util'
import { describe, expect, it } from 'vitest'

const execFileAsync = promisify(execFile)
const cliBuild = resolve('dist-cli')
const humanCli = join(cliBuild, 'human.mjs')

describe('compiled CLI entry points', () => {
  it('renders help from the relocated CLI bundle without a native addon', async () => {
    const cwd = await mkdtemp(join(tmpdir(), 'ai-agent-sdk-cli-bundle-'))
    try {
      await cp(cliBuild, cwd, { recursive: true })
      const result = await execFileAsync(process.execPath, [join(cwd, 'human.mjs'), '--help'], {
        cwd,
        env: { ...process.env, NODE_PATH: '' },
      })
      expect(result.stdout).toContain('Usage')
    } finally {
      await rm(cwd, { recursive: true, force: true })
    }
  })

  it('performs a Codex dry run without network or credential writes', async () => {
    const cwd = await mkdtemp(join(tmpdir(), 'ai-agent-sdk-cli-smoke-'))
    const authPath = join(cwd, '.providers/.codex/auth.json')
    const result = await execFileAsync(process.execPath, [
      humanCli,
      '--dry-run',
      '--provider', 'codex',
      '--model', 'gpt-6-luna',
    ], {
      cwd,
      env: { ...process.env, AI_AGENT_SDK_CODEX_AUTH: authPath },
    })
    expect(result.stdout).toContain('gpt-6-luna')
    await expect(access(authPath)).rejects.toMatchObject({ code: 'ENOENT' })
  })
})

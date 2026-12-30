import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import type { ConfinedArgv } from '@alvin0/ai-agent-sdk-sandbox'
import {
  confinedEnv, parseCpuTime, sandboxChildStarted, sandboxEnv, sandboxSpawnOptions,
} from '@alvin0/ai-agent-sdk-sandbox-node'

const root = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(root, 'sandbox_supervisor.json')

it('scrubs ambient credentials and uses confinement markers and a dedicated child status channel', () => {
  const env = {
    PATH: '/bin', HOME: '/test', LANG: 'C', CUSTOM: 'allowed', OTHER: 'no',
    api_key: 'synthetic', MY_TOKEN: 'synthetic', AUTH_ID: 'synthetic', COOKIE: 'synthetic', X_PRIVATE_KEY: 'synthetic',
    NOTATOKEN: 'ordinary', AI_AGENT_SDK_SANDBOX: 'wrong', AI_AGENT_SDK_SANDBOX_MODE: 'wrong',
  }
  const allow = ['CUSTOM', 'api_key', 'MY_TOKEN', 'AUTH_ID', 'X_PRIVATE_KEY', 'COOKIE', 'NOTATOKEN']
  const runner = { statusFd: 3, env: sandboxEnv('bwrap', 'read-only') } as ConfinedArgv
  const frames = ['', '{"child-pid":7}', '{"exit-code":0}', '{"error":"not started"}']
  const clocks = ['0:03.40', '2-01:02:03', '00:09', 'bad']
  const report = {
    env, allow, baseline: confinedEnv({}, { env }), spawn: sandboxSpawnOptions(runner, { env, allow }),
    inherited: confinedEnv(runner.env, { env, inherit: true }),
    frames: frames.map(text => [text, sandboxChildStarted(runner, text)]),
    clocks: clocks.map(text => [text, parseCpuTime(text)]),
  }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

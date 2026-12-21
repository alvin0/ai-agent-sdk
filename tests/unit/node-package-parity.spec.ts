import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { confinedEnv, insideSandbox, isSecretEnvName } from '@alvin0/ai-agent-sdk-sandbox-node'
import { discoverFileSystemSkills } from '@alvin0/ai-agent-sdk-skill-filesystem'
import { expect, it } from 'vitest'
import { createReportedServerClose } from '../../packages/mcp-node-server/src/server/close.ts'
import type { ObservedStdioTransport } from '../../packages/mcp-node-server/src/server/observed-transport.ts'
import mcp from '../fixtures/parity/mcp-node-server/close.json' with { type: 'json' }
import sandbox from '../fixtures/parity/sandbox-node/environment.json' with { type: 'json' }
import skill from '../fixtures/parity/skill-filesystem/metadata.json' with { type: 'json' }

it('replays TypeScript sandbox environment filtering', () => {
  const options = { env: sandbox.env, allow: sandbox.allow }
  expect(confinedEnv(sandbox.additions, options)).toEqual(sandbox.result)
  expect(confinedEnv(sandbox.additions, { ...options, inherit: true })).toEqual(sandbox.inherited)
  expect(insideSandbox(sandbox.result)).toBe(sandbox.inside)
  expect(Object.keys(sandbox.env).map(name => [name, isSecretEnvName(name)])).toEqual(sandbox.names)
})

it.each(mcp)('replays the TypeScript MCP stdio $kind close report', async ({ kind, result }) => {
  const transport = {
    activeRequests: kind === 'timeout' ? 1 : 0,
    whenIdle: async () => { if (kind === 'timeout') await new Promise(() => {}) },
  } as ObservedStdioTransport
  const close = createReportedServerClose({ async close() {
    if (kind === 'failed') throw new Error('offline fixture')
  } }, transport, 10)
  await expect(close(kind === 'aborted' ? { signal: AbortSignal.abort('fixture') } : undefined)).resolves.toEqual(result)
})

it('replays TypeScript metadata discovery and skill activation', async () => {
  const root = await mkdtemp(join(tmpdir(), 'sdk-skill-parity-'))
  try {
    const directory = join(root, 'offline')
    await mkdir(join(directory, 'agents'), { recursive: true })
    await writeFile(join(directory, 'SKILL.md'), skill.skill)
    await writeFile(join(directory, 'agents', 'openai.yaml'), skill.yaml)
    const [definition] = await discoverFileSystemSkills({ roots: [root] })
    expect(definition).toMatchObject(skill.expected)
  } finally {
    await rm(root, { recursive: true, force: true })
  }
})

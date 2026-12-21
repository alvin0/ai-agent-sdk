import { readFileSync } from 'node:fs'
import { expect, it, vi } from 'vitest'
import { probeRunner, type RunnerId } from '../../packages/sandbox-node/src/select.ts'

const host = vi.hoisted(() => ({ spawnSync: vi.fn() }))
vi.mock('node:child_process', async importOriginal => ({
  ...await importOriginal<typeof import('node:child_process')>(),
  spawnSync: host.spawnSync,
}))

interface Fixture {
  runner: RunnerId
  replies: ('throws' | { status: number; stdout?: string; stderr?: string })[]
  accepted: boolean
  calls: { program: string; args: string[]; options: object }[]
}
const fixtures = JSON.parse(readFileSync(
  new URL('../fixtures/parity/sandbox-node/runner-probe.json', import.meta.url), 'utf8',
)) as Fixture[]

it.each(fixtures)('replays runner probe $runner %#', ({ runner, replies, accepted, calls }) => {
  host.spawnSync.mockReset()
  const queue = [...replies]
  host.spawnSync.mockImplementation(() => {
    const next = queue.shift()
    if (next === 'throws') throw new Error('spawn failure')
    return next
  })
  expect(probeRunner(runner, '/workspace', 25)).toBe(accepted)
  expect(host.spawnSync.mock.calls).toEqual(calls.map(({ program, args, options }) => [program, args, options]))
})

import { spawnSync } from 'node:child_process'
import { nodeTypeScriptFlags } from '../helpers/node-typescript-flags.ts'
import { fileURLToPath } from 'node:url'
import { expect, it } from 'vitest'

it('releases registry adapters and callbacks while disposed handles remain reachable', () => {
  const harness = fileURLToPath(new URL(
    '../fixtures/registry-retention.mjs', import.meta.url,
  ))
  const result = spawnSync(process.execPath, ['--expose-gc', ...nodeTypeScriptFlags, harness], {
    encoding: 'utf8', timeout: 60_000,
  })
  expect(result.status, result.stderr).toBe(0)
  const evidence = JSON.parse(result.stdout) as {
    heldDisposers: number
    alive: Record<string, number>
    providerCount: number
  }
  expect(evidence.heldDisposers).toBe(400)
  expect(evidence.alive).toEqual({ 'listener-payload': 0, 'middleware-payload': 0, adapter: 0, 'plugin-payload': 0 })
  expect(evidence.providerCount).toBe(0)
}, 90_000) // above the child deadline: the probe transforms TypeScript at boot

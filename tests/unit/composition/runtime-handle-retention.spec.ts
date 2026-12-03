import { execFileSync } from 'node:child_process'
import { nodeTypeScriptFlags } from '../../helpers/node-typescript-flags.ts'
import { fileURLToPath } from 'node:url'
import { expect, it } from 'vitest'

it('releases completed session ownership while retaining handles, iterators, results and replayable events', () => {
  const script = fileURLToPath(new URL(
    '../../fixtures/session-handle-retention.mjs', import.meta.url,
  ))
  expect(() => execFileSync(process.execPath, [
    '--expose-gc', ...nodeTypeScriptFlags, '--no-warnings', script,
  ], { timeout: 60_000, stdio: 'pipe' })).not.toThrow()
}, 90_000) // above the child deadline: the probe transforms TypeScript at boot (~13s alone, more under a parallel run)

it('collects dropped runtime sessions and their hooks while keeping live sessions tracked until close', () => {
  const script = fileURLToPath(new URL('../../fixtures/session-lifecycle-retention.mjs', import.meta.url))
  execFileSync(process.execPath, [
    '--expose-gc', ...nodeTypeScriptFlags, '--no-warnings', script,
  ], { timeout: 60_000, stdio: 'pipe' })
}, 90_000)

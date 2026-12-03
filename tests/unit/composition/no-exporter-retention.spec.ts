import { execFileSync } from 'node:child_process'
import { nodeTypeScriptFlags } from '../../helpers/node-typescript-flags.ts'
import { fileURLToPath } from 'node:url'
import { expect, it } from 'vitest'

it('collects terminal report payloads while keeping a runtime without exporters open', () => {
  const script = fileURLToPath(new URL(
    '../../fixtures/no-exporter-retention.mjs', import.meta.url,
  ))
  expect(() => execFileSync(process.execPath, [
    '--expose-gc', ...nodeTypeScriptFlags, '--no-warnings', script,
  ], { timeout: 60_000, stdio: 'pipe' })).not.toThrow()
}, 90_000) // above the child deadline: the probe transforms TypeScript at boot (~13s alone, more under a parallel run)

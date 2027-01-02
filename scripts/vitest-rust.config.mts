import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { mergeConfig } from 'vitest/config'
import { reportFlags } from './rust-build/worker-report.mts'
import { workerResults } from './rust-build/worker-results.mts'
import rootConfig from '../vitest.config.ts'
import { runtimePackages, workspace } from './rust-build/common.mts'

// The forced setup selects the runtime before tests load the canonical JS
// modules. Keep the package entry's module identities and leave child processes
// free to select their runtime through the installed package entry points.
const alias = runtimePackages.flatMap(({ root, nodeOnly }) => {
  const extension = nodeOnly ? '.mjs' : '.js'
  const manifest = JSON.parse(readFileSync(resolve(root, 'package.json'), 'utf8')) as {
    name: string
    exports: Record<string, string | { types?: string }>
  }
  return Object.entries(manifest.exports).flatMap(([key, value]) => {
    if (typeof value === 'string' || value.types === undefined) return []
    const name = key === '.' ? manifest.name : manifest.name + key.slice(1)
    return [{ find: new RegExp(`^${name}$`), replacement: resolve(root, value.types.replace(/\.d\.m?ts$/, extension)) }]
  })
})

const workers = workerResults()

export default mergeConfig(rootConfig, {
  root: workspace,
  resolve: { alias },
  test: {
    maxWorkers: 2,
    sequence: { sequencer: workers.sequencer },
    execArgv: reportFlags(process.env.SDK_TEST_RUST_DISPATCH),
    reporters: ['default', ...(process.env.GITHUB_ACTIONS === 'true' ? ['github-actions'] : []), workers.reporter],
    setupFiles: [
      resolve(workspace, 'scripts/rust-build/worker-entry.mts'),
      resolve(workspace, 'scripts/rust-build/vitest-setup.mts'),
    ],
    server: { deps: { inline: [/@alvin0\/ai-agent-sdk/] } },
  },
})

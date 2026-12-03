import { cpSync, mkdirSync, writeFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { workspace } from '../rust-build/common.mts'

export const packedCompanions = ['a2a', 'mcp', 'sandbox'] as const
export type PackedCompanion = typeof packedCompanions[number]

const probes = {
  a2a: {
    fixture: 'packages/a2a/fixtures/node/companion-policy.mjs', extension: 'mjs',
    run: 'runCompanionFixture', getter: 'getA2ARustRuntime', className: 'A2AStream', method: 'event',
  },
  mcp: {
    fixture: 'packages/mcp/fixtures/shared/smoke.mjs', extension: 'js',
    run: 'runPackedMcpFixture', getter: 'getMcpRuntime', method: 'mcpCatalogPlan',
  },
  sandbox: {
    fixture: 'scripts/fixtures/packed-companion/sandbox.mjs', extension: 'js',
    run: 'runCompanionFixture', getter: 'getSandboxRuntime', method: 'sandboxGrantPlan',
  },
} as const

export function packedCompanionId(slug: PackedCompanion): string {
  return `@alvin0/ai-agent-sdk-${slug}`
}

/** Stage the actual package entry point and a probe of its private Rust dispatch. */
export function stagePackedCompanionEvidence(
  directory: string, slug: PackedCompanion, installedAt = directory,
): void {
  const probe = probes[slug]
  mkdirSync(directory, { recursive: true })
  cpSync(join(workspace, probe.fixture), join(directory, 'companion-fixture.mjs'))
  for (const file of ['companion-evidence.mjs', 'companion-node.mjs']) {
    cpSync(join(workspace, 'scripts', 'fixtures', 'packed-companion', file), join(directory, file))
  }
  const registry = join(installedAt, 'node_modules', packedCompanionId(slug), 'dist', 'internal', 'rust-runtime')
  const path = relative(directory, join(registry, `index.${probe.extension}`)).replaceAll('\\', '/')
  const specifier = path.startsWith('.') ? path : `./${path}`
  writeFileSync(join(directory, 'companion-runtime.mjs'), `export * from ${JSON.stringify(specifier)}\n`)
  writeFileSync(join(directory, 'companion-config.mjs'), `export const probe = ${JSON.stringify({ slug, ...probe })}\n`)
}

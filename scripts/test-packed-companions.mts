import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { assertSingleInstalledPackage } from './contracts/installed-tree.mts'
import { stagePackedCompanionEvidence } from './contracts/packed-companion-fixture.mts'
import { packedSdkArchive } from './contracts/sdk-archives.mts'
import { runPackedCommand as run } from './packed-command.mts'

const [archives, carrier, originalCore, ...extra] = process.argv.slice(2)
if (archives === undefined || carrier === undefined || originalCore === undefined || extra.length > 0) {
  throw new Error('Usage: test-packed-companions.mts <archive-directory> <native-carrier> <original-core-archive>')
}

type Companion = 'a2a' | 'mcp' | 'sandbox'
type Engine = 'native' | 'wasm'
interface Consumer {
  readonly slugs: readonly Companion[]
  readonly peer?: string
}

const targets: readonly Consumer[] = [{ slugs: ['a2a', 'mcp'], peer: resolve(originalCore) }, { slugs: ['sandbox'] }]
const root = mkdtempSync(join(tmpdir(), 'sdk-companion-archives-'))
const archiveDirectory = resolve(archives)
const carrierArchive = resolve(carrier)

try {
  for (const target of targets) {
    for (const engine of ['native', 'wasm'] as const) {
      const consumer = install(target, engine)
      for (const slug of target.slugs) verifyCompanion(slug, engine, consumer)
    }
  }
} finally {
  rmSync(root, { recursive: true, force: true })
}

function install(target: Consumer, engine: Engine): string {
  const consumer = join(root, `${target.slugs[0]}-${engine}`)
  mkdirSync(consumer)
  writeFileSync(join(consumer, 'package.json'), '{"name":"packed-companion-consumer","private":true}\n')
  const tarballs = target.slugs.map(slug => packedSdkArchive(archiveDirectory, slug))
  if (target.peer !== undefined) tarballs.push(target.peer)
  const carrierArgs = engine === 'native' ? [carrierArchive] : ['--omit=optional']
  run('npm', [
    'install', '--prefer-offline', '--ignore-scripts', '--no-package-lock', '--no-audit', '--no-fund',
    ...tarballs, ...carrierArgs,
  ], consumer)
  const core = '@alvin0/ai-agent-sdk-core'
  if (target.peer !== undefined) assertSingleInstalledPackage(consumer, core)
  else if (existsSync(join(consumer, 'node_modules', core))) {
    throw new Error('Standalone sandbox installed the Core SDK')
  }
  return consumer
}

function verifyCompanion(slug: Companion, engine: Engine, consumer: string): void {
  assertSingleInstalledPackage(consumer, `@alvin0/ai-agent-sdk-${slug}`)
  const probe = join(consumer, slug)
  stagePackedCompanionEvidence(probe, slug, consumer)
  const command = join(probe, 'companion-node.mjs')
  run(process.execPath, [command, engine], probe)
  run('bun', [command, engine], probe)
  if (engine === 'wasm') {
    run(process.execPath, ['--no-experimental-require-module', command, 'unavailable'], probe)
  }
  const peer = slug === 'sandbox' ? 'with no Core peer' : 'with the original Core peer'
  console.log(`${slug} passed Node/Bun ${engine} ${peer}`)
}

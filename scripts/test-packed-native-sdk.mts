import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { assertSingleInstalledPackage } from './contracts/installed-tree.mts'
import { packedCompanions, packedCompanionId, stagePackedCompanionEvidence } from
  './contracts/packed-companion-fixture.mts'
import {
  assertPackedProtocolEvidence, packedCoreId, packedProtocolId, packedProtocols, stagePackedProtocolEvidence,
} from './contracts/packed-protocol-fixture.mts'
import { packedSdkArchive } from './contracts/sdk-archives.mts'
import { runPackedCommand as run } from './packed-command.mts'
import { corePackage } from './rust-build/common.mts'

const [archives, carrier, ...extra] = process.argv.slice(2)
if (archives === undefined || carrier === undefined || extra.length > 0) {
  throw new Error('Usage: node scripts/test-packed-native-sdk.mts <SDK archive directory> <native carrier tarball>')
}
const archiveDirectory = resolve(archives)
const carrierArchive = resolve(carrier)
const packageIds = [packedCoreId, ...packedProtocols.map(packedProtocolId)]
const slugs = ['core', ...packedProtocols.map(protocol => protocol.slug)]
const temporaryRoot = mkdtempSync(join(tmpdir(), 'sdk-public-native-'))
const consumer = join(temporaryRoot, 'consumer')

try {
  stageCore(consumer)
  installSdkArchives(consumer, slugs, ['--offline', '--cache', join(temporaryRoot, 'npm-cache')])

  for (const id of packageIds) assertSingleInstalledPackage(consumer, id)
  const core = run(process.execPath, ['smoke.mjs', '--require-native'], consumer)
  if (!core.trimEnd().endsWith('node:pass')) throw new Error(`Invalid public Core evidence: ${core}`)
  console.log('Core public model, tool, and streaming checks passed on Native')

  for (const protocol of packedProtocols) {
    const probe = join(consumer, protocol.slug)
    stagePackedProtocolEvidence(probe, protocol, consumer)
    const evidence: unknown = JSON.parse(run(process.execPath, [join(probe, 'node-evidence.mjs')], consumer))
    assertPackedProtocolEvidence(protocol, evidence, protocol.slug, { wire: 'native' })
    console.log(`${protocol.slug} public wire request and stream passed on Native`)
  }
  const companionConsumer = join(temporaryRoot, 'companions')
  mkdirSync(companionConsumer)
  installSdkArchives(companionConsumer, ['core', ...packedCompanions], ['--prefer-offline'])
  assertSingleInstalledPackage(companionConsumer, packedCoreId)
  for (const slug of packedCompanions) {
    assertSingleInstalledPackage(companionConsumer, packedCompanionId(slug))
    const probe = join(companionConsumer, slug)
    stagePackedCompanionEvidence(probe, slug, companionConsumer)
    const evidence = run(process.execPath, [join(probe, 'companion-node.mjs'), 'native'], companionConsumer)
    console.log(`${slug} public policy passed on Native ${evidence.trim()}`)
  }
} finally {
  rmSync(temporaryRoot, { recursive: true, force: true })
}

function installSdkArchives(directory: string, domains: readonly string[], options: readonly string[]): void {
  const tarballs = [carrierArchive, ...domains.map(slug => packedSdkArchive(archiveDirectory, slug))]
  run('npm', [
    'install', ...options, '--ignore-scripts', '--no-package-lock', '--no-audit', '--no-fund', '--no-update-notifier',
    ...tarballs,
  ], directory)
}

function stageCore(directory: string): void {
  const fixtures = join(corePackage, 'fixtures')
  cpSync(join(fixtures, 'node'), directory, { recursive: true })
  cpSync(join(fixtures, 'shared'), join(directory, 'shared'), { recursive: true })
}

import { cpSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { extname, join, resolve } from 'node:path'
import { parseArgs } from 'node:util'
import { assertSingleInstalledPackage } from './contracts/installed-tree.mts'
import {
  assertPackedProtocolEvidence, packedCoreId, packedProtocolId, packedProtocols, stagePackedProtocolEvidence,
} from './contracts/packed-protocol-fixture.mts'
import { packedSdkArchive } from './contracts/sdk-archives.mts'
import { verifyWorkerBundle } from './contracts/worker-bundle.mts'
import { runLocalWorker } from './contracts/worker-runtime.mts'
import { checkWorkerStreams } from './contracts/worker-stream.mts'
import { runPackedCommand as run } from './packed-command.mts'
import { runtimePackage, workspace } from './rust-build/common.mts'

const { values } = parseArgs({ options: {
  tarballs: { type: 'string' }, 'output-dir': { type: 'string' },
} })
const companions = ['mcp', 'sandbox'] as const
const slugs = ['core', ...packedProtocols.map(protocol => protocol.slug), ...companions]
const fixture = join(workspace, 'scripts', 'fixtures', 'packed-worker-matrix')
const wrangler = join(workspace, 'node_modules', 'wrangler', 'bin', 'wrangler.js')
const outputDirectory = values['output-dir']
const consumer = prepareDirectory(outputDirectory)

try {
  const archives = sdkArchives(values.tarballs)
  const wasm = installSdk(consumer, archives)
  stageWorker(consumer)
  const bundle = verifyWorkerBundle(wrangler, consumer, wasm)
  writeUnbundledConfig(bundle)
  for (const flag of ['legacy_module_registry', 'new_module_registry']) {
    const flags = ['--no-bundle', '--compatibility-flag', flag, '--compatibility-flag', 'enable_request_signal']
    const evidence = await runLocalWorker(wrangler, bundle, flags, checkWorkerStreams)
    assertEvidence(evidence, flag)
    console.log(`workerd ${flag}: seven WASM packages, streamed HTTP tool result and client cancellation passed`)
  }
  if (outputDirectory !== undefined) console.log(`Verified Worker files: ${bundle}`)
} finally {
  if (outputDirectory === undefined) rmSync(consumer, { recursive: true, force: true })
}

function prepareDirectory(output: string | undefined): string {
  if (output === undefined) return mkdtempSync(join(tmpdir(), 'sdk-packed-worker-matrix-'))
  const directory = resolve(output)
  mkdirSync(directory, { recursive: true })
  if (readdirSync(directory).length !== 0) throw new Error(`Output directory must be empty: ${directory}`)
  return directory
}

function sdkArchives(supplied: string | undefined): string[] {
  const directory = supplied === undefined ? join(consumer, 'artifacts') : resolve(supplied)
  if (supplied === undefined) {
    mkdirSync(directory)
    for (const slug of slugs) packLocalSdk(slug, directory)
  }
  return slugs.map(slug => packedSdkArchive(directory, slug))
}

function packLocalSdk(slug: string, directory: string): void {
  const root = runtimePackage(slug).root
  const args = ['pack', '--pack-destination', directory]
  if (process.platform === 'win32') {
    run('npm', ['exec', '--yes', '--package=pnpm@11.25.0', '--', 'pnpm', ...args], root)
  } else {
    run('pnpm', args, root)
  }
}

function installSdk(directory: string, archives: readonly string[]): string[] {
  writeFileSync(join(directory, 'package.json'), JSON.stringify({ type: 'module', private: true }))
  run('npm', ['install', '--offline', '--ignore-scripts', '--no-package-lock', '--no-audit', '--no-fund',
    ...archives], directory)
  const packageIds = [packedCoreId, ...packedProtocols.map(packedProtocolId),
    ...companions.map(slug => `@alvin0/ai-agent-sdk-${slug}`)]
  return packageIds.map(packageId => {
    assertSingleInstalledPackage(directory, packageId)
    const edge = join(directory, 'node_modules', packageId, 'dist-edge')
    const files = readdirSync(edge).filter(path => extname(path) === '.wasm')
    if (files.length !== 1) throw new Error(`Expected one installed WASM asset for ${packageId}`)
    return join(edge, files[0]!)
  })
}

function stageWorker(directory: string): void {
  const core = join(runtimePackage('core').root, 'fixtures')
  cpSync(fixture, directory, { recursive: true })
  cpSync(join(core, 'worker', 'worker.mjs'), join(directory, 'core-probe.mjs'))
  cpSync(join(core, 'shared'), join(directory, 'shared'), { recursive: true })
  const coreRegistry = `./node_modules/${packedCoreId}/dist/internal/rust-runtime/index.js`
  writeFileSync(join(directory, 'core-binding.mjs'), `export * from ${JSON.stringify(coreRegistry)}\n`)
  cpSync(join(runtimePackage('mcp').root, 'fixtures', 'shared', 'smoke.mjs'), join(directory, 'mcp-smoke.mjs'))
  for (const slug of companions) {
    const registry = `./node_modules/@alvin0/ai-agent-sdk-${slug}/dist/internal/rust-runtime/index.js`
    writeFileSync(join(directory, `${slug}-binding.mjs`), `export * from ${JSON.stringify(registry)}\n`)
  }
  for (const protocol of packedProtocols) {
    stagePackedProtocolEvidence(join(directory, protocol.slug), protocol, directory)
  }
}

function writeUnbundledConfig(bundle: string): void {
  const scripts = readdirSync(bundle).filter(path => ['.js', '.mjs'].includes(extname(path)))
  if (scripts.length !== 1) throw new Error(`Expected one emitted Worker entry, got ${JSON.stringify(scripts)}`)
  writeFileSync(join(bundle, 'wrangler.jsonc'), JSON.stringify({
    name: 'sdk-packed-worker-matrix',
    main: scripts[0],
    compatibility_date: '2026-09-02',
    compatibility_flags: ['enable_request_signal'],
    no_bundle: true,
    find_additional_modules: true,
    rules: [{ type: 'CompiledWasm', globs: ['**/*.wasm'], fallthrough: true }],
    send_metrics: false,
  }, null, 2) + '\n')
}

function assertEvidence(value: unknown, mode: string): void {
  const matrix = value as {
    core?: {
      readonly calls?: unknown; readonly result?: Record<string, unknown>
      readonly runEngine?: unknown; readonly sessions?: unknown
    }
    protocols?: Record<string, unknown>
    companions?: Record<string, number>
  }
  const core = matrix.core
  if (!validCoreResult(core?.result) || !positiveCalls(core?.calls)) {
    throw new Error(`Invalid core isolation evidence under ${mode}: ${JSON.stringify(core)}`)
  }
  if (core?.runEngine !== true || core.sessions !== 1) {
    throw new Error(`The packed Rust session did not run under ${mode}`)
  }
  assertProtocols(matrix.protocols, mode)
  for (const slug of companions) {
    const calls = matrix.companions?.[slug]
    if (!positiveCalls(calls)) {
      throw new Error(`Missing ${slug} WASM dispatch under ${mode}`)
    }
  }
}

function positiveCalls(value: unknown): boolean {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 1
}

function validCoreResult(result: Record<string, unknown> | undefined): boolean {
  return result !== undefined && result.rustBackend === 'wasm' && result.status === 'success'
    && result.totalTokens === 7 && result.runtimeContracts === true
    && result.buffer === 'undefined' && result.process === 'undefined'
}

function assertProtocols(results: Record<string, unknown> | undefined, mode: string): void {
  if (results === undefined || Object.keys(results).length !== packedProtocols.length) {
    throw new Error(`Expected every protocol in one workerd response under ${mode}`)
  }
  for (const protocol of packedProtocols) {
    assertPackedProtocolEvidence(protocol, results[protocol.id], `workerd ${mode} ${protocol.id}`, { wire: 'wasm' })
  }
}

import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import {
  cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { extname, join, relative, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'
import { chromium } from 'playwright'
import { assertSingleInstalledPackage } from './contracts/installed-tree.mts'
import {
  assertPackedProtocolEvidence, packedCoreId, packedProtocolId, packedProtocols,
  stagePackedProtocolEvidence, type PackedBackend,
} from './contracts/packed-protocol-fixture.mts'
import { packedSdkArchive } from './contracts/sdk-archives.mts'
import { verifyWorkerBundle } from './contracts/worker-bundle.mts'
import { runLocalWorker } from './contracts/worker-runtime.mts'
import { runPackedCommand as run } from './packed-command.mts'
import { runtimePackage } from './rust-build/common.mts'
import { stagePackedCarrierSkew } from './contracts/packed-carrier-skew.mts'

const packageName = process.argv[2]
const registeredProtocol = packedProtocols.find(entry => entry.slug === packageName)
if (registeredProtocol === undefined) throw new Error(`expected one of ${packedProtocols.map(p => p.slug).join(', ')}`)
const protocol = registeredProtocol
const { values: options } = parseArgs({ args: process.argv.slice(3), options: {
  'native-tarball': { type: 'string' },
  'original-core-tarball': { type: 'string' },
  'original-protocol-tarball': { type: 'string' },
  'sdk-archives': { type: 'string' },
} })
const nativeTarball = resolveOption(options['native-tarball'])
const originalCore = resolveOption(options['original-core-tarball'])
const originalProtocol = resolveOption(options['original-protocol-tarball'])
if (originalProtocol !== undefined && originalCore === undefined) {
  throw new Error('An original protocol tarball requires --original-core-tarball')
}

const workspaceRoot = resolve(fileURLToPath(new URL('..', import.meta.url)))
const packageRoot = join(workspaceRoot, 'packages', protocol.slug)
const coreRoot = join(workspaceRoot, 'packages', 'core')
const coreId = packedCoreId
const protocolId = packedProtocolId(protocol)
const sdkArchives = options['sdk-archives']
const [coreTarball, protocolTarball] = sdkArchives === undefined
  ? packCurrent()
  : [packedSdkArchive(sdkArchives, 'core'), packedSdkArchive(sdkArchives, protocol.slug)]
const temporaryRoot = mkdtempSync(join(tmpdir(), `ai-agent-sdk-${packageName}-pack-`))
try {
  const portablePackages = [coreTarball, protocolTarball]
  const standards = prepareConsumer('standards', 'standards', portablePackages)
  run(process.execPath, ['smoke.mjs'], standards)
  const browser = prepareConsumer('browser', 'browser', portablePackages)
  const worker = prepareConsumer('worker', 'worker', portablePackages)
  if (nativeTarball !== undefined) testStrictLocal(standards, nativeTarball)
  if (originalCore !== undefined) testOriginalCore(originalCore, originalProtocol)
  await testBrowser(browser)
  await testWorker(worker)
  process.stdout.write(`packed ${packageName} runtime matrix passed: ${relative(workspaceRoot, protocolTarball)}\n`)
} finally {
  rmSync(temporaryRoot, { recursive: true, force: true })
}

function pack(root: string, destination: string): string {
  const output = run('npm', [
    'exec', '--yes', '--package=pnpm@11.25.0', '--',
    'pnpm', 'pack', '--pack-destination', destination,
  ], root)
  const tarball = output.split(/\r?\n/).map(line => line.trim()).findLast(line => line.endsWith('.tgz'))
  if (!tarball) throw new Error(`pnpm pack did not report a tarball for ${root}`)
  return resolve(root, tarball)
}

function packCurrent(): readonly [string, string] {
  const artifacts = join(packageRoot, 'artifacts')
  mkdirSync(artifacts, { recursive: true })
  const runArtifacts = mkdtempSync(join(artifacts, 'protocol-packed-'))
  return [pack(coreRoot, runArtifacts), pack(packageRoot, runArtifacts)]
}

function resolveOption(value: string | undefined): string | undefined {
  return value === undefined ? undefined : resolve(value)
}

function prepareConsumer(name: string, fixture: string, tarballs: readonly string[]): string {
  const consumer = join(temporaryRoot, name)
  cpSync(join(packageRoot, 'fixtures', fixture), consumer, { recursive: true })
  run('npm', [
    'install', '--offline', '--ignore-scripts', '--no-package-lock', '--no-audit', '--no-fund', ...tarballs,
  ], consumer)
  assertSingleInstalledPackage(consumer, coreId)
  assertSingleInstalledPackage(consumer, protocolId)
  stagePackedProtocolEvidence(consumer, protocol)
  if (fixture === 'browser') updateBrowserImports(consumer)
  return consumer
}

function updateBrowserImports(consumer: string): void {
  const indexPath = join(consumer, 'index.html')
  let index = readFileSync(indexPath, 'utf8')
  for (const name of [coreId, protocolId]) {
    const target = `/node_modules/${name}`
    index = index.replace(`${target}/dist/index.js`, `${target}/${browserEntry(consumer, name)}`)
  }
  writeFileSync(indexPath, index)
}

function browserEntry(consumer: string, name: string): string {
  const pkg = JSON.parse(readFileSync(join(consumer, 'node_modules', name, 'package.json'), 'utf8')) as {
    exports: Record<string, { browser?: string; import?: string; default?: string }>
  }
  const entry = pkg.exports['.']
  return (entry?.browser ?? entry?.import ?? entry?.default ?? './dist/index.js').replace(/^\.\//, '')
}

type Backend = PackedBackend

function testStrictLocal(standards: string, addon: string): void {
  const wasm = nodeEvidence(process.execPath, standards)
  assertFixture(wasm, 'Node WASM', 'wasm')
  const recovered = JSON.parse(run(process.execPath, ['node-evidence.mjs', '--without-finalizers'], standards))
  assert.deepEqual(recovered, wasm)
  const native = prepareConsumer('native', 'standards', [coreTarball, protocolTarball, addon])
  assertFixture(nodeEvidence(process.execPath, native), 'Node native', 'native')
  assertFixture(nodeEvidence('bun', native), 'Bun native', 'native')
  const withoutWasm = ['--no-experimental-require-module']
  assert.throws(() => nodeEvidence(process.execPath, standards, withoutWasm),
    error => error instanceof Error
      && /ModelError\]?: /.test(error.message)
      && error.message.includes(protocolId + ' requires a native or WASM Rust runtime'))
  testNativeCarrierSkew(native)
}

function testNativeCarrierSkew(consumer: string): void {
  const report = stagePackedCarrierSkew(consumer)
  report()
  assertFixture(nodeEvidence(process.execPath, consumer), 'Same-version carrier without the ABI handshake', 'wasm')

  const expectedRevision = runtimePackage(protocol.slug).nativeAbi
  const scenarios: Array<readonly [number, string]> = [
    [0, 'Missing wire feature'],
    [expectedRevision + 1, 'Newer wire revision'],
  ]
  if (expectedRevision > 1) scenarios.push([expectedRevision - 1, 'Older same-version wire revision'])
  for (const [revision, description] of scenarios) {
    report({ domain: protocol.slug, revision })
    assertFixture(nodeEvidence(process.execPath, consumer), description, 'wasm', 'native')
  }
}

function testOriginalCore(core: string, wire: string | undefined): void {
  const compatible = prepareConsumer('original-peer', 'standards', [core, protocolTarball])
  const expected = nativeTarball === undefined ? undefined : 'wasm'
  assertFixture(nodeEvidence(process.execPath, compatible), 'Original core peer', expected, 'typescript')
  if (nativeTarball !== undefined) {
    const native = prepareConsumer('original-peer-native', 'standards', [core, protocolTarball, nativeTarball])
    assertFixture(nodeEvidence(process.execPath, native), 'Original core peer with native wire', 'native', 'typescript')
  }
  if (wire === undefined) return
  const original = prepareConsumer('original', 'standards', [core, wire])
  assertFixture(nodeEvidence(process.execPath, original), 'Original protocol and core', 'typescript')
  const originalWire = prepareConsumer('original-wire', 'standards', [coreTarball, wire])
  assertFixture(nodeEvidence(process.execPath, originalWire), 'Original codec with WASM core', 'typescript', 'wasm')
  if (nativeTarball === undefined) return
  const nativeCore = prepareConsumer('original-wire-native', 'standards', [coreTarball, wire, nativeTarball])
  assertFixture(nodeEvidence(process.execPath, nativeCore), 'Original codec with Native core', 'typescript', 'native')
}

function nodeEvidence(command: string, consumer: string, args: readonly string[] = []): unknown {
  return JSON.parse(run(command, [...args, 'node-evidence.mjs'], consumer))
}

async function testBrowser(consumer: string): Promise<void> {
  const server = createServer((request, response) => {
    const url = new URL(request.url ?? '/', 'http://127.0.0.1')
    const requested = url.pathname === '/' ? '/index.html' : url.pathname
    const target = resolve(consumer, `.${requested}`)
    if (!target.startsWith(`${resolve(consumer)}${sep}`) || !existsSync(target)) {
      response.writeHead(404).end()
      return
    }
    response.writeHead(200, { 'content-type': browserContentType(target) }).end(readFileSync(target))
  })
  await new Promise<void>((resolvePromise, reject) => {
    server.once('error', reject)
    server.listen(0, '127.0.0.1', resolvePromise)
  })
  const address = server.address()
  if (!address || typeof address === 'string') throw new Error('browser fixture server has no TCP address')
  const chrome = existsSync('/usr/bin/google-chrome') ? realpathSync('/usr/bin/google-chrome') : undefined
  let browser: Awaited<ReturnType<typeof chromium.launch>> | undefined
  try {
    browser = await chromium.launch({ headless: true, ...(chrome ? { executablePath: chrome } : {}) })
    const page = await browser.newPage()
    await page.goto(`http://127.0.0.1:${address.port}/`)
    await page.waitForFunction(() => '__protocolFixture' in globalThis)
    assertFixture(await page.evaluate(() => (
      globalThis as typeof globalThis & { __protocolFixture: unknown }
    ).__protocolFixture), 'Chromium', expectedBrowserBackend())
  } finally {
    try { await browser?.close() } finally {
      await new Promise<void>(resolvePromise => server.close(() => resolvePromise()))
    }
  }
}

async function testWorker(consumer: string): Promise<void> {
  const wrangler = join(workspaceRoot, 'node_modules', 'wrangler', 'bin', 'wrangler.js')
  if (nativeTarball !== undefined) verifyWorkerBundle(wrangler, consumer)
  assertFixture(await runLocalWorker(wrangler, consumer), 'workerd', expectedBrowserBackend())
}

function expectedBrowserBackend(): Backend | undefined {
  return nativeTarball === undefined ? undefined : 'wasm'
}

function browserContentType(path: string): string {
  switch (extname(path)) {
    case '.js': case '.mjs': return 'text/javascript'
    case '.wasm': return 'application/wasm'
    default: return 'text/html'
  }
}

function assertFixture(value: unknown, runtime: string, wire?: Backend, core = wire): void {
  assertPackedProtocolEvidence(protocol, value, runtime, { wire, core })
}

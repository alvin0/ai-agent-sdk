import { spawn, type ChildProcess } from 'node:child_process'
import { createServer } from 'node:http'
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { extname, join, relative, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'
import { chromium } from 'playwright'
import { rolldown } from 'rolldown'
import { createViteServer } from 'vitest/node'
import { stagePackedCarrierSkew } from '../../../scripts/contracts/packed-carrier-skew.mts'
import { verifyWorkerBundle } from '../../../scripts/contracts/worker-bundle.mts'
import { runPackedCommand as run } from '../../../scripts/packed-command.mts'
import { packedSdkArchive } from '../../../scripts/contracts/sdk-archives.mts'
import { runtimePackage } from '../../../scripts/rust-build/common.mts'

const packageRoot = resolve(fileURLToPath(new URL('..', import.meta.url)))
const workspaceRoot = resolve(packageRoot, '../..')
const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: { 'sdk-archives': { type: 'string' }, deno: { type: 'boolean' } },
})
if (positionals.length > 1) throw new Error('Expected at most one native carrier tarball')
const archives = values['sdk-archives']
const tarball = archives === undefined ? packCurrent() : packedSdkArchive(archives, 'core')
const nativeTarball = positionals[0] === undefined ? undefined : resolve(positionals[0])

const temporaryRoot = mkdtempSync(join(tmpdir(), 'ai-agent-sdk-core-pack-'))
try {
  const consumers = new Map<string, string>()
  for (const name of ['standards', 'node', 'node-portable', 'browser', 'worker', 'types']) {
    const consumer = join(temporaryRoot, name)
    const fixture = name === 'node-portable' ? 'node' : name
    cpSync(join(packageRoot, 'fixtures', fixture), consumer, { recursive: true })
    cpSync(join(packageRoot, 'fixtures', 'shared'), join(consumer, 'shared'), { recursive: true })
    installConsumer(consumer, name === 'node' ? nativeTarball : undefined)
    consumers.set(name, consumer)
  }

  const portableArgs = nativeTarball === undefined ? [] : ['--require-wasm']
  run(process.execPath, ['smoke.mjs', ...portableArgs], required(consumers, 'standards'))
  run(process.execPath, ['smoke.mjs', ...portableArgs, '--without-finalizers'], required(consumers, 'standards'))
  if (values.deno) {
    const consumer = required(consumers, 'standards')
    const deno = process.env.AI_AGENT_SDK_DENO_BIN ?? 'deno'
    const args = [
      'run', '--cached-only', '--node-modules-dir=manual', '--no-prompt',
      '--deny-net', '--deny-env', '--deny-ffi', '--deny-run', '--deny-write',
      `--allow-read=${consumer}`, 'smoke.mjs', '--require-web-entry', '--require-wasm',
    ]
    run(deno, args, consumer)
    run(deno, [...args, '--without-finalizers'], consumer)
  }
  const backendArgs = nativeTarball === undefined ? [] : ['--require-native']
  const nodeConsumer = required(consumers, 'node')
  run(process.execPath, ['smoke.mjs', ...backendArgs], nodeConsumer)
  if (nativeTarball !== undefined) {
    run(process.execPath, ['older-node-smoke.mjs'], nodeConsumer)
    run(process.execPath, ['worker-smoke.mjs'], nodeConsumer)
    run('bun', ['smoke.mjs', ...backendArgs], nodeConsumer)
    testOlderCoreCarrier(nodeConsumer)
  }
  const portableNodeConsumer = required(consumers, 'node-portable')
  run(process.execPath, ['esm-only-smoke.mjs'], portableNodeConsumer)
  await testBundledNode(portableNodeConsumer)
  await testViteSsr(portableNodeConsumer)
  run(process.execPath, [join(workspaceRoot, 'node_modules/typescript/bin/tsc'), '-p', 'tsconfig.json'],
    required(consumers, 'types'))
  await testBrowser(required(consumers, 'browser'))
  await testWorker(required(consumers, 'worker'))
  const matrix = nativeTarball === undefined
    ? 'core' : 'core Rust (native Node and Bun, WASM Node, browser and workerd)'
  process.stdout.write(`packed ${matrix} runtime matrix passed: ${relative(workspaceRoot, tarball)}\n`)
} finally {
  rmSync(temporaryRoot, { recursive: true, force: true })
}

function packCurrent(): string {
  const artifacts = join(packageRoot, 'artifacts')
  mkdirSync(artifacts, { recursive: true })
  const runArtifacts = mkdtempSync(join(artifacts, 'core-packed-'))
  const packed = run('npm', [
    'exec', '--yes', '--package=pnpm@11.25.0', '--', 'pnpm', 'pack', '--pack-destination', runArtifacts,
  ], packageRoot)
  const filename = packed.split(/\r?\n/).map(line => line.trim()).findLast(line => line.endsWith('.tgz'))
  if (filename === undefined) throw new Error('pnpm pack did not report a tarball filename')
  return resolve(packageRoot, filename)
}

function required(values: ReadonlyMap<string, string>, key: string): string {
  const value = values.get(key)
  if (!value) throw new Error(`missing ${key} fixture`)
  return value
}

function installConsumer(consumer: string, hostAddon: string | undefined): void {
  // The carrier packages may not be published yet. Only the Node/Bun consumer gets the local native tarball.
  const addonArgs = hostAddon === undefined ? ['--omit=optional'] : [hostAddon]
  run('npm', [
    'install', '--offline', '--ignore-scripts', '--no-package-lock', '--no-audit', '--no-fund', tarball, ...addonArgs,
  ], consumer)
}

function testOlderCoreCarrier(consumer: string): void {
  const report = stagePackedCarrierSkew(consumer)
  report({ domain: 'core', revision: runtimePackage('core').nativeAbi - 1 })
  run(process.execPath, ['smoke.mjs', '--require-wasm'], consumer)
}

async function testBundledNode(consumer: string): Promise<void> {
  const sdk = join(consumer, 'node_modules/@alvin0/ai-agent-sdk-core')
  const hasWasm = existsSync(join(sdk, 'dist-web/wasm-bytes.js'))
  const args = nativeTarball !== undefined || hasWasm ? ['--require-wasm'] : []
  run(process.execPath, ['smoke.mjs', ...args], consumer)
  const output = resolve(consumer, '../relocated')
  mkdirSync(output)
  const bundle = await rolldown({ input: join(consumer, 'smoke.mjs'), platform: 'node' })
  try {
    for (const [format, filename] of [['esm', 'smoke.mjs'], ['cjs', 'smoke.cjs']] as const) {
      const file = join(output, filename)
      await bundle.write({ file, format, codeSplitting: false })
      run(process.execPath, [file, ...args], output)
    }
  } finally {
    await bundle.close()
  }
}

async function testViteSsr(consumer: string): Promise<void> {
  const server = await createViteServer({
    root: consumer,
    configFile: false,
    appType: 'custom',
    server: { middlewareMode: true, watch: null, ws: false },
    ssr: { noExternal: ['@alvin0/ai-agent-sdk-core'] },
  })
  try {
    const { smoke } = await server.ssrLoadModule('/smoke.mjs')
    if (!(smoke instanceof Promise)) throw new Error('Vite SSR did not load the packed Core smoke test')
    await smoke
  } finally {
    await server.close()
  }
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
    const contentType = fixtureContentType(target)
    response.writeHead(200, { 'content-type': contentType }).end(readFileSync(target))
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
    const url = `http://127.0.0.1:${address.port}/`
    await checkBrowser(browser, url)
    if (existsSync(join(consumer, 'node_modules/@alvin0/ai-agent-sdk-core/dist-web/wasm-bytes.js'))) {
      await checkBrowser(browser, url, true)
    }
  } finally {
    try { await browser?.close() } finally {
      await new Promise<void>(resolvePromise => server.close(() => resolvePromise()))
    }
  }
}

async function checkBrowser(browser: Awaited<ReturnType<typeof chromium.launch>>, url: string, legacy = false) {
  const page = await browser.newPage()
  try {
    if (legacy) await page.addInitScript(() => {
      Object.defineProperty(Uint8Array, 'fromBase64', { value: undefined })
    })
    await page.goto(url)
    await page.waitForFunction(() => '__coreFixture' in globalThis)
    const result = await page.evaluate(() =>
      (globalThis as typeof globalThis & { __coreFixture: unknown }).__coreFixture)
    assertFixture(result, 5, legacy ? 'browser with atob' : 'browser')
    if (legacy && (result as PackedEvidence).rustBackend !== 'wasm') {
      throw new Error('expected browser with atob to load WASM')
    }
  } finally {
    await page.close()
  }
}

async function testWorker(consumer: string): Promise<void> {
  const port = await availablePort()
  const wrangler = join(workspaceRoot, 'node_modules', 'wrangler', 'bin', 'wrangler.js')
  if (nativeTarball !== undefined) verifyWorkerBundle(wrangler, consumer)
  const child = spawn(process.execPath, [
    wrangler, 'dev', '--local', '--config', 'wrangler.jsonc', '--ip', '127.0.0.1',
    '--port', String(port), '--inspector-port', '0',
  ], {
    cwd: consumer,
    env: process.env,
    stdio: ['ignore', 'pipe', 'pipe'],
    windowsHide: true,
  })
  let output = ''
  child.stdout?.on('data', chunk => { output = `${output}${String(chunk)}`.slice(-16_384) })
  child.stderr?.on('data', chunk => { output = `${output}${String(chunk)}`.slice(-16_384) })
  try {
    const response = await poll(`http://127.0.0.1:${port}`, child)
    if (!response.ok) throw new Error(`Worker fixture returned HTTP ${response.status}\n${await response.text()}`)
    assertFixture(await response.json(), 7, 'worker')
  } catch (error) {
    throw new Error(`Worker packed fixture failed\n${output}`, { cause: error })
  } finally {
    await stop(child)
  }
}

function fixtureContentType(path: string): string {
  switch (extname(path)) {
    case '.js': case '.mjs': return 'text/javascript'
    case '.wasm': return 'application/wasm'
    default: return 'text/html'
  }
}

function assertFixture(value: unknown, totalTokens: number, runtime: string): void {
  const result = value as PackedEvidence
  if (nativeTarball !== undefined && result.rustBackend !== 'wasm') {
    throw new Error(`expected ${runtime} to load WASM, observed ${String(result.rustBackend)}`)
  }
  if (!validBasicEvidence(result, totalTokens) || !validOverflowEvidence(result)
    || !validLogicEvidence(result) || !validOptimizationEvidence(result) || result.runtimeContracts !== true
    || !validProviderTopology(result)) {
    throw new Error(`${runtime} fixture returned invalid evidence: ${JSON.stringify(result)}`)
  }
}

function validProviderTopology(result: PackedEvidence): boolean {
  const expectedProviders = [
    { route: 'route-a', pluginId: 'account-a', family: 'openai' },
    { route: 'route-b', pluginId: 'account-b', family: 'openai' },
  ]
  const expectedCatalogs = [
    { route: 'route-a', pluginId: 'account-a', family: 'openai', model: 'model-a' },
    { route: 'route-b', pluginId: 'account-b', family: 'openai', model: 'model-b' },
  ]
  return JSON.stringify(result.topology?.providers) === JSON.stringify(expectedProviders)
    && JSON.stringify(result.topology?.catalogs) === JSON.stringify(expectedCatalogs)
}

interface PackedEvidence {
  traceId?: unknown; status?: unknown; totalTokens?: unknown; buffer?: unknown; process?: unknown;
  runtimeContracts?: unknown;
  rustBackend?: unknown;
    overflow?: { settled?: unknown; authoritative?: unknown; errorCode?: unknown; attempts?: unknown };
    topology?: { providers?: unknown; catalogs?: unknown };
    logic?: { admission?: unknown; completion?: unknown; cancellation?: unknown; compaction?: unknown };
    optimization?: { fused?: unknown; packed?: unknown; verified?: unknown } }

function validBasicEvidence(result: PackedEvidence, totalTokens: number): boolean {
  return typeof result.traceId === 'string' && /^[0-9a-f]{32}$/.test(result.traceId)
    && result.status === 'success' && result.totalTokens === totalTokens
    && result.buffer === 'undefined' && result.process === 'undefined'
}

function validOverflowEvidence(result: PackedEvidence): boolean {
  return result.overflow?.settled === true && result.overflow.authoritative === false
    && result.overflow.errorCode === 'USAGE_COUNTER_OVERFLOW' && result.overflow.attempts === 1
}

function validLogicEvidence(result: PackedEvidence): boolean {
  return result.logic?.admission === true && result.logic.completion === true && result.logic.cancellation === true
    && result.logic.compaction === true
}

function validOptimizationEvidence(result: PackedEvidence): boolean {
  return result.optimization?.fused === true && result.optimization.packed === true
    && result.optimization.verified === true
}

async function availablePort(): Promise<number> {
  const server = createServer()
  await new Promise<void>((resolvePromise, reject) => {
    server.once('error', reject)
    server.listen(0, '127.0.0.1', resolvePromise)
  })
  const address = server.address()
  if (!address || typeof address === 'string') throw new Error('could not allocate fixture port')
  await new Promise<void>(resolvePromise => server.close(() => resolvePromise()))
  return address.port
}

async function poll(url: string, child: ChildProcess): Promise<Response> {
  const deadline = Date.now() + 20_000
  while (Date.now() < deadline) {
    if (child.exitCode !== null) throw new Error(`wrangler exited with ${child.exitCode}`)
    try {
      const response = await fetch(url, { signal: AbortSignal.timeout(5_000) })
      if (response.status !== 503) return response
      await response.body?.cancel()
    } catch { /* server is still starting */ }
    await new Promise(resolvePromise => setTimeout(resolvePromise, 100))
  }
  throw new Error('wrangler did not become ready within 20 seconds')
}

async function stop(child: ChildProcess): Promise<void> {
  if (child.exitCode !== null) return
  child.kill('SIGTERM')
  await Promise.race([
    new Promise<void>(resolvePromise => child.once('exit', () => resolvePromise())),
    new Promise<void>(resolvePromise => setTimeout(resolvePromise, 5_000)),
  ])
  if (child.exitCode === null) child.kill('SIGKILL')
}

import assert from 'node:assert/strict'
import { spawn, type ChildProcess } from 'node:child_process'
import { once } from 'node:events'
import { cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { assertSingleInstalledPackage } from './contracts/installed-tree.mts'
import { runPackedCommand as run } from './packed-command.mts'
import { corePackage, workspace } from './rust-build/common.mts'

const [original, candidate, ...extra] = process.argv.slice(2)
if (original === undefined || candidate === undefined || extra.length > 0) {
  throw new Error('Usage: node scripts/test-packed-next-edge.mts <TypeScript core tarball> <Rust-backed core tarball>')
}

const coreId = '@alvin0/ai-agent-sdk-core'
const temporaryRoot = mkdtempSync(join(tmpdir(), 'sdk-packed-next-edge-'))
const route = join(workspace, 'scripts', 'fixtures', 'packed-next-edge', 'route.js')
const next = join('node_modules', 'next', 'dist', 'bin', 'next')
process.env.NEXT_TELEMETRY_DISABLED = '1'

type RuntimeEvidence = {
  host: string
  backend: string
  abortSignalAny: string
  contracts: true | string
  runEngine: true | 'missing-abort-signal-any'
}

try {
  const baseline = install('original', resolve(original), false)
  const refined = install('candidate', resolve(candidate), true)
  for (const bundler of ['--turbopack', '--webpack']) {
    const originalEvidence = await verify(baseline, bundler, 'original')
    const candidateEvidence = await verify(refined, bundler, 'wasm')
    const { runEngine: _candidateEngine, ...candidateContracts } = candidateEvidence
    const { runEngine: _originalEngine, ...originalContracts } = originalEvidence
    assert.deepEqual(candidateContracts, originalContracts, `Production Next.js Edge parity failed for ${bundler}`)
    console.log(`Next.js 16.4.5 ${bundler} production: Node contracts passed, Edge WASM block projection passed, `
      + `Edge contracts ${candidateEvidence.contracts}, Edge run engine passed`)
  }
} finally {
  rmSync(temporaryRoot, { recursive: true, force: true })
}

function install(label: string, archive: string, rustBacked: boolean): string {
  const directory = join(temporaryRoot, label)
  const appRoute = join(directory, 'app', 'api', 'sdk')
  mkdirSync(appRoute, { recursive: true })
  writeFileSync(join(directory, 'package.json'), JSON.stringify({ private: true }))
  run('npm', ['install', '--ignore-scripts', '--no-audit', '--no-fund', '--prefer-offline',
    'next@16.4.5', 'react@19.3.1', 'react-dom@19.3.1', archive], directory)
  assertSingleInstalledPackage(directory, coreId)
  cpSync(join(corePackage, 'fixtures', 'shared'), join(directory, 'shared'), { recursive: true })
  cpSync(route, join(appRoute, 'route.js'))
  const nodeRoute = join(directory, 'app', 'api', 'sdk-node')
  mkdirSync(nodeRoute, { recursive: true })
  writeFileSync(join(nodeRoute, 'route.js'), `import { GET as runContracts } from '../sdk/route.js'
export function GET() { return runContracts() }
`)
  const backend = rustBacked
    ? `export { getRustRuntime, installRustRuntime } from './node_modules/${coreId}/dist/internal/rust-runtime/index.js'
import { rustRuntimeBackend as backend } from './node_modules/${coreId}/dist/internal/rust-runtime/index.js'
export const rustRuntimeBackend = () => backend() ?? 'typescript'
`
    : "export const rustRuntimeBackend = () => 'original'\nexport const getRustRuntime = () => undefined\nexport const installRustRuntime = () => {}\n"
  writeFileSync(join(directory, 'core-binding.js'), backend)
  return directory
}

async function verify(
  directory: string, bundler: string, expectedBackend: 'original' | 'wasm',
): Promise<Omit<RuntimeEvidence, 'backend'>> {
  rmSync(join(directory, '.next'), { recursive: true, force: true })
  run(process.execPath, [next, 'build', bundler], directory)
  const child = spawn(process.execPath, [next, 'start', '--hostname', '127.0.0.1', '--port', '0'], {
    cwd: directory, stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true,
  })
  let logs = ''
  child.stdout?.on('data', chunk => { logs = `${logs}${String(chunk)}`.slice(-16_384) })
  child.stderr?.on('data', chunk => { logs = `${logs}${String(chunk)}`.slice(-16_384) })
  let spawnError: Error | undefined
  child.once('error', error => { spawnError = error })
  try {
    const address = await awaitServer(() => logs, () => child.exitCode, () => spawnError)
    const node = await runtimeEvidence(`${address}/api/sdk-node`)
    assert.equal(node.host, 'nodejs')
    assert.equal(node.abortSignalAny, 'function')
    assert.equal(node.contracts, true)
    assert.equal(node.runEngine, true)
    assert.equal(node.backend, expectedBackend)
    const { backend, ...evidence } = await runtimeEvidence(`${address}/api/sdk`)
    assert.equal(backend, expectedBackend)
    assert.equal(evidence.host, 'edge-runtime')
    assert.equal(evidence.contracts, evidence.abortSignalAny === 'function' ? true : 'missing-abort-signal-any')
    assert.equal(evidence.runEngine, expectedBackend === 'wasm' || evidence.abortSignalAny === 'function' ? true : 'missing-abort-signal-any')
    return evidence
  } catch (cause) {
    throw new Error(`Packed Next.js Edge failed for ${expectedBackend} ${bundler}\n${logs}`, { cause })
  } finally {
    await stop(child)
  }
}

async function runtimeEvidence(url: string): Promise<RuntimeEvidence> {
  const response = await fetch(url, { signal: AbortSignal.timeout(15_000) })
  if (!response.ok) throw new Error(`HTTP ${response.status} from ${url}: ${(await response.text()).slice(0, 500)}`)
  return await response.json() as RuntimeEvidence
}

async function awaitServer(
  logs: () => string, exitCode: () => number | null, startupError: () => Error | undefined,
): Promise<string> {
  const signal = AbortSignal.timeout(30_000)
  while (true) {
    const failure = startupError()
    if (failure !== undefined) throw failure
    if (exitCode() !== null) throw new Error('next start exited before readiness')
    const output = logs()
    const address = output.match(/https?:\/\/127\.0\.0\.1:[1-9]\d*/)?.[0]
    if (address !== undefined && output.includes('Ready')) return address
    await delay(50, undefined, { signal })
  }
}

async function stop(child: ChildProcess): Promise<void> {
  if (child.pid === undefined || child.exitCode !== null || child.signalCode !== null) return
  const closed = once(child, 'close', { signal: AbortSignal.timeout(10_000) })
  const timer = setTimeout(() => child.kill('SIGKILL'), 5_000)
  child.kill('SIGTERM')
  try { await closed } finally { clearTimeout(timer) }
}

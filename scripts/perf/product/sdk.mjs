import assert from 'node:assert/strict'
import { readFileSync, realpathSync, statSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { gzipSync } from 'node:zlib'
import baseline from './baseline/package.json' with { type: 'json' }

const prefix = '@alvin0/ai-agent-sdk-'
const bindings = ['core', 'protocol-responses', 'protocol-openai-chat-completions']

// Resolve dependencies from the package that imports them. pnpm may install the
// protocols under the provider instead of linking them at the consumer root.
export function installation(root, published) {
  for (const slug of ['core', 'provider-openai']) {
    realpathSync(join(root, 'node_modules', prefix + slug))
  }
  const consumer = createRequire(resolve(root, 'package.json'))
  const provider = createRequire(consumer.resolve(prefix + 'provider-openai'))
  const versions = {}
  const paths = {}
  for (const [name, expected] of Object.entries(baseline.dependencies)) {
    const owner = name === prefix + 'provider-openai' || name === prefix + 'core' ? consumer : provider
    const path = owner.resolve(name + '/package.json')
    const manifest = JSON.parse(readFileSync(path, 'utf8'))
    assert.equal(manifest.name, name)
    if (published) assert.equal(manifest.version, expected, name)
    const slug = name.slice(prefix.length)
    versions[slug] = manifest.version
    paths[slug] = dirname(path)
  }
  assert.equal(provider.resolve(prefix + 'core'), consumer.resolve(prefix + 'core'), 'Mixed core installations')
  const entry = consumer.resolve(prefix + 'core')
  const distribution = published ? 'dist' : 'dist-node'
  assert.equal(dirname(entry), join(paths.core, distribution), 'Wrong SDK distribution for ' + root)
  return { root: realpathSync(root), paths, versions }
}

export async function binarySizes({ paths }) {
  const { default: platforms, expectedAbi } = await import(pathToFileURL(join(paths.core, 'dist-node/platforms.js')))
  const wasm = readFileSync(join(paths.core, 'dist-node', expectedAbi.binary))
  const { platform, arch } = process
  const header = platform === 'linux' ? process.report.getReport().header : undefined
  const libc = header && (header.glibcVersionRuntime || header.glibcVersionCompiler ? 'glibc' : 'musl')
  const host = platforms.find(p => p.os === platform && p.cpu === arch && p.libc === libc)
  let sdkNodeBytes = null
  if (host) {
    const sdk = createRequire(join(paths.core, 'dist-node/runtime.js'))
    try {
      sdkNodeBytes = statSync(sdk.resolve(prefix + 'core-native-' + host.suffix)).size
    } catch (error) {
      if (error.code !== 'MODULE_NOT_FOUND') throw error
    }
  }
  return { wasmBytes: wasm.length, wasmGzipBytes: gzipSync(wasm).length, sdkNodeBytes }
}

const extraImports = {
  direct: ['core/agent'],
  'team-2': ['core/agent'],
  'team-3': ['core/agent'],
  observation: ['core/observability'],
  'runtime-http': ['provider-openai'],
  'start-runtime': ['provider-openai'],
  'embedMany-3': ['core/provider', 'core/embedding'],
  'embedMany-256': ['core/provider', 'core/embedding'],
}

export async function loadSdk(root, name) {
  const consumer = createRequire(resolve(root, 'package.json'))
  const load = slug => import(pathToFileURL(consumer.resolve(prefix + slug)))
  const modules = ['core', ...extraImports[name] ?? []]
  return Object.assign({}, ...await Promise.all(modules.map(load)))
}

// A missing carrier or an ABI mismatch silently selects WASM in a normal app.
export async function verifyBackend(root, backend, name) {
  const { paths } = installation(root, false)
  const providers = extraImports[name]?.includes('provider-openai')
  for (const slug of providers ? bindings : ['core']) {
    const file = join(paths[slug], 'dist/internal/rust-runtime/index.js')
    const runtime = await import(pathToFileURL(file))
    assert.equal(runtime.rustRuntimeBackend(), backend, slug + ' selected the wrong backend')
  }
}

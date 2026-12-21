import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createRequire, registerHooks } from 'node:module'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { nativePlatform } from '../../rust-build/common.mts'

export const cases = new Map()
const names = {
  'emits one attempt': 'P51 dispatch',
  'keeps the ledger': 'P51 ledger',
  'resolves the credential': 'P23',
  'keeps every Copilot': 'P1 origin',
  'refuses a cleartext': 'P1 cleartext',
  'carries the provider-authored message': 'P41 message',
}
export function register(name, fn) {
  for (const [prefix, key] of Object.entries(names)) {
    if (!name.startsWith(prefix)) continue
    assert(!cases.has(key))
    cases.set(key, fn)
  }
}

function replace(source, pattern, replacement) {
  const result = source.replace(pattern, replacement)
  assert.notEqual(result, source, String(pattern))
  return result
}

// Keep the repository's actual seed loops, fixtures and assertions. No test
// files or bundles are written. Only the untimed audit injects event counts.
function spec(url, audit) {
  let source = replace(readFileSync(new URL(url), 'utf8'),
    "import { describe, expect, it } from 'vitest'",
    "import { expect } from 'vitest'\nimport { register as it } from '" + import.meta.url +
      "'\nfunction describe(_name, suite) { suite() }")
  source = source.replaceAll(/'\.\.\/\.\.\/packages\/([\w-]+)\/src\/index\.ts'/g, "'@alvin0/ai-agent-sdk-$1'")
  if (!audit) return source
  const site = url.includes('attempts.spec') ? 'dispatches.push(step)'
    : url.includes('errors.spec') ? 'urls.push(url)' : 'const surface = surfaceOf(url.pathname)'
  const dispatch = url.includes('headers.spec')
    ? "if (surface === 'chat' || surface === 'responses') globalThis.countProvider('dispatches')"
    : "globalThis.countProvider('dispatches')"
  return replace(source, site, site + '\n    ' + dispatch)
}

// Load only the MCP jobs and peer from P3, without running its CLI or
// initializing unrelated companion packages.
function mcpSource(url) {
  const source = readFileSync(new URL(url), 'utf8')
  function slice(start, end) {
    const from = source.indexOf(start)
    const to = source.indexOf(end, from)
    assert(from > 0 && to > from)
    return source.slice(from, to)
  }
  return "import assert from 'node:assert/strict'\nexport async function* mcp(load, pattern) {\n" +
    slice('  const { InMemoryTransport }', '  const { Role, TaskState }') +
    '}\nexport ' + slice('async function peerCase(', 'async function worker(')
}

const visited = new WeakSet()
function instrument(binding) {
  function wrap(name, value) {
    return new Proxy(value, {
      apply(target, receiver, args) {
        globalThis.countProvider('entries')
        if (name === 'chatSlots' || name === 'responsesSerialize') globalThis.countProvider('encodes')
        return Reflect.apply(target, receiver, args)
      },
      construct(target, args, derived) {
        globalThis.countProvider('entries')
        return Reflect.construct(target, args, derived)
      },
    })
  }
  return Object.fromEntries(Object.entries(binding).map(([name, value]) => {
    if (typeof value !== 'function') return [name, value]
    const proto = value.prototype
    if (proto && !visited.has(proto)) {
      visited.add(proto)
      for (const [key, desc] of Object.entries(Object.getOwnPropertyDescriptors(proto))) {
        if (key !== 'constructor' && desc.configurable && typeof desc.value === 'function') {
          Object.defineProperty(proto, key, { ...desc, value: wrap(name + '.' + key, desc.value) })
        }
      }
    }
    return [name, wrap(name, value)]
  }))
}

export async function setup(lane, group, audit) {
  const root = resolve(lane === 'ts' ? process.env.TS_ROOT ?? '/tmp/sdk-baseline-65bdc1d'
    : process.env.SDK_ROOT ?? process.cwd())
  const file = (...parts) => pathToFileURL(resolve(root, ...parts)).href
  const entry = (slug, subpath = '') => {
    const pkg = resolve(root, 'packages', slug)
    const manifest = JSON.parse(readFileSync(resolve(pkg, 'package.json'), 'utf8'))
    const path = manifest.exports[subpath ? './' + subpath : '.'].types
    return file(pkg, path.replace(/\.d\.(m?)ts$/, '.$1js'))
  }
  const prefix = '@alvin0/ai-agent-sdk-'
  registerHooks({
    resolve(id, context, next) {
      if (!id.startsWith(prefix) || id.endsWith('/package.json')) return next(id, context)
      const [slug, ...path] = id.slice(prefix.length).split('/')
      return { shortCircuit: true, url: entry(slug, path.join('/')) }
    },
    load(url, context, next) {
      if (url.endsWith('/p3-boundary-ab.mts')) {
        return { shortCircuit: true, source: mcpSource(url), format: 'module-typescript' }
      }
      if (/\/tests\/unit\/copilot-.*\.spec\.ts$/.test(url)) {
        return { shortCircuit: true, source: spec(url, audit), format: 'module-typescript' }
      }
      if (audit && group === 'provider') {
        const ts = lane === 'ts' && url.endsWith('/provider-http/dist/index.js')
        const rust = lane !== 'ts' && /\/core\/dist\/model-stream[^/]*\.js$/.test(url)
        if (ts || rust) {
          const source = replace(readFileSync(new URL(url), 'utf8'),
            ts ? /const encoded = JSON.stringify\(value\);/ : /JSON.stringify\(\[[^\n;]+?\.startProviderAttempt,typeof \w+\]\)/,
            ts ? "$& globalThis.countProvider('encodes');" : "(globalThis.countProvider('admissions'),$&)")
          return { shortCircuit: true, source, format: 'module' }
        }
      }
      return next(url, context)
    },
  })
  if (lane !== 'ts') {
    const addon = lane === 'native' && createRequire(import.meta.url)(resolve(root, 'rust/npm', nativePlatform().suffix, 'sdk.node'))
    const slugs = group === 'provider' ? ['core', 'protocol-openai-chat-completions', 'protocol-responses'] : ['core', 'mcp']
    for (const slug of slugs) {
      const loader = await import(file('packages', slug, 'dist/internal/rust-runtime/index.js'))
      const stage = resolve(root, process.env.CARGO_TARGET_DIR ?? 'target', 'sdk-wasm' + (slug === 'core' ? '' : '-' + slug))
      const binding = addon || await import(file(stage, 'sdk.js'))
      if (!addon) binding.initSync({ module: readFileSync(resolve(stage, 'sdk_bg.wasm')) })
      const encoder = addon && slug === 'core'
        ? (await import('../../rust-build/loaders/node-context-utf16.mjs')).encodeContextUtf16 : undefined
      loader.installRustRuntime(lane, audit ? instrument(binding) : binding, undefined, encoder)
      assert.equal(loader.rustRuntimeBackend(), lane)
    }
  }
  return (slug, subpath) => import(entry(slug, subpath))
}

export async function providers() {
  for (const name of ['attempts', 'adapter-headers', 'cross-provider-errors']) {
    await import('../../../tests/unit/copilot-' + name + '.spec.ts')
  }
  assert.equal(cases.size, 6)
  return [...cases]
}

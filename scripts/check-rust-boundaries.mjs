#!/usr/bin/env node
import { execFileSync } from 'node:child_process'
import { readFileSync, readdirSync } from 'node:fs'
import { dirname, join, relative, resolve, sep } from 'node:path'
import { measureCoreDebt } from './measure-core-debt.mjs'

const root = process.cwd()
const core = 'ai-agent-sdk-core'
const wasm = 'ai-agent-sdk-wasm'
const checkedCasts = new Set(['clippy::cast_possible_truncation', 'clippy::cast_sign_loss'])
const nativeTypedArray = join('rust', 'native', 'src', 'typed_array.rs')
const nativeJsGlue = join('rust', 'native', 'src', 'js_glue.rs')
const portableHost = join('rust', 'core', 'src', 'io.rs')
const runEngine = join('rust', 'core', 'src', 'run_engine')
const sdkVersion = JSON.parse(readFileSync(join(root, 'packages/core/package.json'), 'utf8')).version
const policies = new Map([
  [core, {
    directory: 'core',
    dependencies: new Map([
      ['serde', null],
      ['futures-util', null], // Local scheduling of host effects without a runtime dependency.
      ['serde_json', [null, 'dev']],
      // The error classifiers and Chat number formatter use feature-gated portable dependencies.
      ['regex', null],
      ['ryu-js', null],
      ['url', null], // OAuth and Cloud Code endpoint parsing in portable provider policy.
      ['base64', null], // Portable Codex JWT, PKCE and inline image decoding.
      ['sha2', null], // Portable SHA-256 for the existing embedding cache-key format.
    ]),
  }],
  ['ai-agent-sdk', {
    directory: 'host',
    dependencies: new Map([[core, null], ['getrandom', null], ['reqwest', null], ['serde', 'dev'],
      ['serde_json', null], ['tokio', [null, 'dev']],
      ['base64', null], ['libc', null], ['rustls-native-certs', null], ['rustix', null],
      ['rquickjs', null], // Isolated model-authored programs, only with code-mode-quickjs.
      ['yaml-rust2', null], // YAML events for bounded skill metadata.
      ['regress', null], // ECMAScript matching for the host's spill store.
    ]),
  }],
  ['ai-agent-sdk-native', {
    directory: 'native',
    // Reuse napi-sys's loader for the optional Node-API 10 property-key symbol on ABI 8.
    // mimalloc serves the addon's own allocations. Most of them are small and end with the call.
    dependencies: new Map([[core, null], ['libloading', null], ['mimalloc', null], ['napi', null],
      ['napi-derive', null], ['napi-build', 'build']]),
  }],
  [wasm, {
    directory: 'wasm',
    dependencies: new Map([[core, null], ['wasm-bindgen', null], ['js-sys', null]]),
  }],
])

const metadata = JSON.parse(execFileSync('cargo', [
  'metadata', '--locked', '--format-version', '1', '--no-deps',
], { cwd: root, encoding: 'utf8' }))
const errors = []

function checkDependency(pkg, dependency, allowed) {
  const { name, kind, path, req, source } = dependency
  if (!allowed.has(name) || ![allowed.get(name)].flat().includes(kind)) {
    errors.push(`${pkg.name} has unreviewed ${kind ?? 'normal'} dependency ${name}`)
    return
  }
  if (name === core) {
    if (path !== join(root, 'rust', 'core') || dependency.optional || dependency.target !== null) {
      errors.push(`${pkg.name} must depend directly on the shared Rust core for every target`)
    }
  } else if (source !== 'registry+https://github.com/rust-lang/crates.io-index' || !/^=\d+\.\d+\.\d+$/.test(req)) {
    errors.push(`${pkg.name} needs an exact crates.io pin for ${name}, found ${req}`)
  }
}

function defaultFeatures(pkg) {
  const enabled = new Set(['default'])
  for (const feature of enabled) {
    for (const edge of pkg.features[feature] ?? []) enabled.add(edge)
  }
  return enabled
}

function checkQuickJs(pkg) {
  const dependency = pkg.dependencies.find(item => item.name === 'rquickjs')
  const engine = pkg.features['code-mode-quickjs'] ?? []
  if (!dependency?.optional || dependency.req !== '=0.15.0' || !engine.includes('dep:rquickjs')) {
    errors.push('ai-agent-sdk needs optional rquickjs =0.15.0 behind code-mode-quickjs')
  }
  const enabled = defaultFeatures(pkg)
  if (enabled.has('code-mode-quickjs') || enabled.has('dep:rquickjs')
    || [...enabled].some(edge => edge.startsWith('rquickjs/'))) {
    errors.push('ai-agent-sdk must not enable QuickJS by default')
  }
}

function checkCargoLints(pkg) {
  const manifest = readFileSync(pkg.manifest_path, 'utf8')
  const lintSettings = /^\s*\[lints\][^\S\n]*(?:#.*)?\r?\n([^[]*)/m.exec(manifest)?.[1]
  if (!lintSettings || !/^\s*workspace\s*=\s*true[^\S\n]*(?:#.*)?$/m.test(lintSettings)) {
    errors.push(`${pkg.name} must inherit workspace lints in Cargo.toml`)
  }
}

function checkPackage(pkg, policy) {
  const expectedManifest = join(root, 'rust', policy.directory, 'Cargo.toml')
  if (pkg.manifest_path !== expectedManifest) errors.push(`${pkg.name} must have its manifest at ${expectedManifest}`)
  checkCargoLints(pkg)
  if (pkg.version !== sdkVersion) {
    errors.push(`${pkg.name}@${pkg.version} must match the core SDK version ${sdkVersion}`)
  }
  if (pkg.name === 'ai-agent-sdk') checkQuickJs(pkg)
  for (const dependency of pkg.dependencies) checkDependency(pkg, dependency, policy.dependencies)
  for (const [name, kinds] of policy.dependencies) {
    for (const kind of [kinds].flat()) {
      if (!pkg.dependencies.some(dependency => dependency.name === name && dependency.kind === kind)) {
        errors.push(`${pkg.name} must depend on ${name} as a ${kind ?? 'normal'} dependency`)
      }
    }
  }
}

function rustSources(pkg) {
  const directory = dirname(pkg.manifest_path)
  return readdirSync(directory, { recursive: true, withFileTypes: true })
    .filter(file => file.isFile() && file.name.endsWith('.rs'))
    .map(file => resolve(file.parentPath, file.name))
}

function checkLintAttributes(source, display) {
  for (const attribute of source.matchAll(/#!?\[([^\]]*)\]/gs)) {
    const body = attribute[1].replace(/\/\*[\s\S]*?\*\/|\/\/[^\n]*/g, '')
    const override = /\b(?:allow|warn)\s*\(/.test(body)
    const expectations = [...body.matchAll(/\bexpect\s*\(([^)]*)\)/g)]
    const next = source.slice(attribute.index + attribute[0].length)
    const unreviewedExpectation = expectations.some(([, expectation]) => invalidExpectation(expectation, display, next))
    if (override || unreviewedExpectation) {
      const line = source.slice(0, attribute.index).split('\n').length
      errors.push(`${display}:${line} weakens lints in source`)
    }
  }
}

function invalidExpectation(body, display, next) {
  const match = /^(.*?)\breason\s*=\s*"([^"\r\n]+)"\s*,?\s*$/s.exec(body)
  if (!match || !match[2].trim()) return true
  const lints = match[1].trim().replace(/,$/, '').split(',').map(lint => lint.trim())
  if (lints.length === 1 && reviewedExpectation(display, lints[0], next)) return false
  return lints.some(lint => !checkedCasts.has(lint))
}

function reviewedExpectation(display, lint, next) {
  if (display === nativeJsGlue) return lint === 'unsafe_code'
  if (display === nativeTypedArray) return lint === 'deprecated'
  return display === portableHost && lint === 'async_fn_in_trait'
    && /^\s*pub trait (Host|ByteStream) \{/.test(next)
}

function checkSource(path) {
  const display = relative(root, path)
  const source = readFileSync(path, 'utf8')
  const lines = source.replace(/\r?\n$/, '').split(/\r?\n/)
  checkLintAttributes(source, display)
  const isRunEngine = display === runEngine + '.rs' || display.startsWith(runEngine + sep)
  if (isRunEngine && /\b(?:Js|JsResult|js_glue|napi|js_sys|wasm_bindgen)\b/.test(source)) {
    errors.push(`${display} must keep the Rust run engine independent of JavaScript bindings`)
  }
  if (lines.length > 400) errors.push(`${display} has ${lines.length} lines (maximum 400)`)
  for (const [index, line] of lines.entries()) {
    if ([...line].length > 120) errors.push(`${display}:${index + 1} exceeds 120 characters`)
  }
}

for (const pkg of metadata.packages) {
  const policy = policies.get(pkg.name)
  if (policy) checkPackage(pkg, policy)
  else errors.push(`Unreviewed Rust workspace crate ${pkg.name}`)
  if (pkg.name === core || pkg.name === wasm) {
    const source = readFileSync(join(dirname(pkg.manifest_path), 'src', 'lib.rs'), 'utf8')
    if (!/^#!\[forbid\(unsafe_code\)\]$/m.test(source)) errors.push(`${pkg.name} must forbid unsafe code`)
  }
  for (const source of rustSources(pkg)) checkSource(source)
}

for (const name of policies.keys()) {
  if (!metadata.packages.some(pkg => pkg.name === name)) errors.push(`Missing Rust workspace crate ${name}`)
}

// Check the same handwritten paths as the ownership report. Reviewers
// still decide whether the bodies contain policy.
const { debt } = measureCoreDebt(root)
console.log(`Core host shell inventory checked. Remaining debt: ${debt} code lines.`)

if (errors.length > 0) {
  for (const error of errors) console.error(`- ${error}`)
  process.exitCode = 1
} else {
  console.log('Rust boundaries passed: native and WASM bindings depend on the same portable core.')
}

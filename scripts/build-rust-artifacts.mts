import { inlineRecordHelpers, specializeCoreImports } from './rust-build/wasm-imports.mts'
import { copyFileSync, mkdirSync, mkdtempSync, renameSync, rmSync } from 'node:fs'
import { resolve } from 'node:path'
import {
  cargoTarget,
  execute,
  nativePlatform,
  rust,
  runtimePackage,
  runtimePackages,
  workspace,
} from './rust-build/common.mts'

const bindgenVersion = '0.2.130'
const wasmTarget = 'wasm32-unknown-unknown'
const wasmProfile = 'wasm-release'
const cargoArguments = ['--locked', '--target-dir', cargoTarget]
// Leaf runtimes keep their protocol data on the heap.
const leafFeatures = new Set([
  'companion-a2a', 'companion-mcp', 'wire-responses', 'wire-openai-chat-completions',
  'wire-anthropic-messages', 'wire-gemini-interactions',
])
const args = process.argv.slice(2)
const wasmOnly = args[0] === '--wasm-only'
const nativeOnly = args[0] === '--native-only'

function buildNative(target?: string): void {
  const platform = nativePlatform(target)
  rust('cargo', ['build', ...cargoArguments, '--release', '-p', 'ai-agent-sdk-native', '--target', platform.target])
  const basename = 'ai_agent_sdk_native'
  const libraries: Record<string, string> = {
    win32: `${basename}.dll`,
    darwin: `lib${basename}.dylib`,
    linux: `lib${basename}.so`,
  }
  const library = libraries[platform.os]
  if (library === undefined) throw new Error(`Unsupported native platform ${platform.os}`)
  const carrier = resolve(workspace, 'rust/npm', platform.suffix)
  const stage = mkdtempSync(resolve(carrier, '.sdk-native-'))
  try {
    const addon = resolve(stage, 'sdk.node')
    copyFileSync(resolve(cargoTarget, platform.target, 'release', library), addon)
    // Replace the inode so macOS never reuses a previously loaded Mach-O signature.
    renameSync(addon, resolve(carrier, 'sdk.node'))
  } finally {
    rmSync(stage, { recursive: true, force: true })
  }
  console.log(`Built native SDK carrier for ${platform.target}`)
}

function buildWasm(slug?: string): void {
  const bindgen = process.env.WASM_BINDGEN ?? 'wasm-bindgen'
  const version = execute(bindgen, ['--version']).trim()
  if (version !== `wasm-bindgen ${bindgenVersion}`) {
    throw new Error(`Expected wasm-bindgen ${bindgenVersion}, got ${version}`)
  }
  const packages = slug === undefined ? runtimePackages : [runtimePackage(slug)]
  for (const pkg of packages) compileWasm(bindgen, pkg.wasmStage, pkg.wasmFeature)
}

function compileWasm(bindgen: string, wasmStage: string, feature?: string): void {
  const features = feature === undefined ? [] : ['--no-default-features', '--features', feature]
  const leaf = feature !== undefined && leafFeatures.has(feature)
  const linkOptions = leaf ? ['--', '-C', 'link-arg=-z', '-C', 'link-arg=stack-size=524288'] : []
  rust('cargo', [leaf ? 'rustc' : 'build', ...cargoArguments, '--profile', wasmProfile, '-p', 'ai-agent-sdk-wasm',
    '--target', wasmTarget, ...features, ...linkOptions])
  mkdirSync(cargoTarget, { recursive: true })
  const stage = mkdtempSync(resolve(cargoTarget, 'sdk-wasm-'))
  try {
    execute(bindgen, [
      '--target', 'web', '--out-dir', stage, '--out-name', 'sdk',
      // The names of the functions are a sixth of the module. Only a stack trace inside Rust shows them.
      '--remove-name-section',
      resolve(cargoTarget, wasmTarget, wasmProfile, 'ai_agent_sdk_wasm.wasm'),
    ])
    inlineRecordHelpers(stage)
    if (feature === undefined) specializeCoreImports(resolve(stage, 'sdk.js'))
    rmSync(wasmStage, { recursive: true, force: true })
    renameSync(stage, wasmStage)
  } finally {
    rmSync(stage, { recursive: true, force: true })
  }
  console.log(`Built WebAssembly SDK at ${wasmStage}`)
}

if (wasmOnly && args.length <= 2) {
  execute(process.execPath, [resolve(workspace, 'scripts/generate-public-types.mjs')])
  buildWasm(args[1])
} else if (nativeOnly && args.length <= 2) {
  buildNative(args[1])
} else if (args.length === 0) {
  execute(process.execPath, [resolve(workspace, 'scripts/generate-public-types.mjs')])
  buildNative()
  buildWasm()
} else {
  throw new Error('Usage: build-rust-artifacts.mts [--wasm-only [package] | --native-only [target]]')
}

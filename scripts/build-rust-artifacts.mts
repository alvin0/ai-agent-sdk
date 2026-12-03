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
const buildArguments = ['build', '--locked', '--release', '--target-dir', cargoTarget]
const args = process.argv.slice(2)
const wasmOnly = args[0] === '--wasm-only'
const nativeOnly = args[0] === '--native-only'

function buildNative(target?: string): void {
  const platform = nativePlatform(target)
  rust('cargo', [...buildArguments, '-p', 'ai-agent-sdk-native', '--target', platform.target])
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
  rust('cargo', [...buildArguments, '-p', 'ai-agent-sdk-wasm', '--target', wasmTarget, ...features])
  mkdirSync(cargoTarget, { recursive: true })
  const stage = mkdtempSync(resolve(cargoTarget, 'sdk-wasm-'))
  try {
    execute(bindgen, [
      '--target', 'web', '--out-dir', stage, '--out-name', 'sdk',
      resolve(cargoTarget, wasmTarget, 'release', 'ai_agent_sdk_wasm.wasm'),
    ])
    rmSync(wasmStage, { recursive: true, force: true })
    renameSync(stage, wasmStage)
  } finally {
    rmSync(stage, { recursive: true, force: true })
  }
  console.log(`Built WebAssembly SDK at ${wasmStage}`)
}

if (wasmOnly && args.length <= 2) {
  buildWasm(args[1])
} else if (nativeOnly && args.length <= 2) {
  buildNative(args[1])
} else if (args.length === 0) {
  buildNative()
  buildWasm()
} else {
  throw new Error('Usage: build-rust-artifacts.mts [--wasm-only [package] | --native-only [target]]')
}

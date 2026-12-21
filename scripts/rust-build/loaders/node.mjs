import { createRequire } from 'node:module'
import host from 'node:process'
import { installRustRuntime, rustRuntimeBackend } from '../dist/internal/rust-runtime/index.js'
import platforms, { expectedAbi } from './platforms.js'
import loadWasm from './fallback.cjs'

const require = createRequire(import.meta.url ?? __filename)

function libcFamily() {
  if (host.platform !== 'linux') return undefined
  // The report includes environment and network details. Share only
  // the platform decision between installed package loaders.
  const key = Symbol.for('@alvin0/ai-agent-sdk/linux-libc')
  if (host[key] === 'glibc' || host[key] === 'musl') return host[key]
  const header = host.report?.getReport().header
  const family = header?.glibcVersionRuntime || header?.glibcVersionCompiler ? 'glibc' : 'musl'
  if (Object.isExtensible(host) && !Object.hasOwn(host, key)) Object.defineProperty(host, key, { value: family })
  return family
}

function loadAddon(suffix) {
  const name = `@alvin0/ai-agent-sdk-core-native-${suffix}`
  try {
    return require(require.resolve(name))
  } catch (error) {
    const code = error?.code
    if (code === 'MODULE_NOT_FOUND' || code === 'ERR_DLOPEN_FAILED' || code === 'ERR_DLOPEN_DISABLED') return undefined
    throw error
  }
}

const libc = libcFamily()
const platform = platforms.find(entry => entry.os === host.platform && entry.cpu === host.arch && entry.libc === libc)
const addon = platform === undefined ? undefined : loadAddon(platform.suffix)
const installed = typeof addon?.nativeSdkAbi === 'function'
  && addon.nativeSdkAbi(expectedAbi.domain) === expectedAbi.version
  && installRustRuntime('native', addon) !== false
if (!installed && host.features?.require_module === true) {
  const fallback = typeof loadWasm === 'function' ? loadWasm() : require('../dist-web/web-sync.js')
  const wasm = fallback?.installedWasm
  // An SSR module runner can maintain its own instance of the runtime registry.
  if (wasm !== undefined && rustRuntimeBackend() === undefined) {
    installRustRuntime('wasm', wasm, wasm.wasmFinalizersAvailable)
  }
}

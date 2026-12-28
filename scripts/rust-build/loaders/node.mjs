import { createRequire as createSdkRequire } from 'node:module'
import { isMainThread } from 'node:worker_threads'
import { dirname, isAbsolute, join } from 'node:path'
import { Buffer } from 'node:buffer'
import { readFileSync } from 'node:fs'
import { gunzipSync } from 'node:zlib'
import * as binding from './sdk.js'
import host from 'node:process'
import { installRustRuntime, rustRuntimeBackend } from '../dist/internal/rust-runtime/index.js'
import platforms, { expectedAbi } from './platforms.js'
import * as fallbackModule from './fallback.cjs'

const fallback = Reflect.get(fallbackModule, 'default')
const anchor = fallback?.filename
const sdkRequire = createSdkRequire(anchor && isAbsolute(anchor) ? anchor : join(host.cwd(), 'sdk.js'))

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
    return sdkRequire(sdkRequire.resolve(name))
  } catch (error) {
    const code = error?.code
    if (code === 'MODULE_NOT_FOUND' || code === 'ERR_DLOPEN_FAILED' || code === 'ERR_DLOPEN_DISABLED') return undefined
    throw error
  }
}

function readBinary() {
  // Bundlers may replace __filename or leave an empty CommonJS namespace.
  if (anchor && isAbsolute(anchor) && anchor.endsWith('fallback.cjs')) {
    try {
      return readFileSync(join(dirname(anchor), expectedAbi.binary))
    } catch (error) {
      if (!['ENOENT', 'EACCES', 'ERR_ACCESS_DENIED'].includes(error?.code)) throw error
    }
  }
  if (fallback?.embedded) return gunzipSync(Buffer.from(fallback.embedded(), 'base64'))
  const manifest = sdkRequire.resolve(`@alvin0/ai-agent-sdk-${expectedAbi.domain}/package.json`)
  return readFileSync(join(dirname(manifest), 'dist-node', expectedAbi.binary))
}

function compiledModule() {
  // Share immutable compiled code only. Each realm must instantiate its own imports and memory.
  const key = Symbol.for(`@alvin0/ai-agent-sdk/wasm/${expectedAbi.wasm}`)
  if (Object.hasOwn(host, key)) return host[key]
  const compiled = new WebAssembly.Module(readBinary())
  if (Object.isExtensible(host)) Object.defineProperty(host, key, { value: compiled })
  return compiled
}

function loadWasm() {
  if (typeof WebAssembly === 'undefined' || !binding.initSync) return
  try {
    binding.initSync({ module: compiledModule() })
  } catch (error) {
    if (error instanceof WebAssembly.CompileError) return
    throw error
  }
  installRustRuntime('wasm', binding, binding.wasmFinalizersAvailable)
}

const libc = libcFamily()
const platform = platforms.find(entry => entry.os === host.platform && entry.cpu === host.arch && entry.libc === libc)
// Loading the carrier can terminate Node before JS can catch an error on
// older hosts (22.12) or when multiple worker isolates share the library.
// Node builtins keep the host realm in a vm. N-API would allocate callbacks,
// promises and result objects there instead of in the importing realm.
const canLoadNative = isMainThread && Number(host.versions.napi) >= 10 && createSdkRequire instanceof Object
const addon = platform && canLoadNative ? loadAddon(platform.suffix) : undefined
const installed = typeof addon?.nativeSdkAbi === 'function'
  && addon.nativeSdkAbi(expectedAbi.domain) === expectedAbi.version
  && installRustRuntime('native', addon) !== false
if (!installed && rustRuntimeBackend() === undefined) loadWasm()

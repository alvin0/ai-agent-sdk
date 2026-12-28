import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { basename, resolve } from 'node:path'
import { createHash } from 'node:crypto'
import { gzipSync } from 'node:zlib'
import { runtimePackage } from './rust-build/common.mts'

type Flavor = 'node' | 'edge' | 'edge-light' | 'web'
const [slug = 'core', option, ...rest] = process.argv.slice(2)
if ((option !== undefined && option !== '--clean') || rest.length > 0) {
  throw new Error('Usage: setup-rust-runtime.mts [package] [--clean]')
}
const { root: packageRoot, wasmStage, edgeWasmFilename, nativeAbi, nodeOnly } = runtimePackage(slug)
const flavors: readonly Flavor[] = nodeOnly ? ['node', 'web'] : ['node', 'edge', 'edge-light', 'web']
const entryExtension = nodeOnly ? '.mjs' : '.js'
const declarationExtension = nodeOnly ? '.d.mts' : '.d.ts'
const clean = option === '--clean'
const wasmPath = resolve(wasmStage, 'sdk_bg.wasm')
const hasWasm = existsSync(wasmPath)
let payload: string | undefined
function compressed(binary: Buffer): string {
  payload ??= gzipSync(binary).toString('base64')
  return payload
}
const defaultWasmUrl = "new URL('sdk_bg.wasm', import.meta.url)"
const { exports: publicExports } = JSON.parse(readFileSync(resolve(packageRoot, 'package.json'), 'utf8')) as {
  exports: Record<string, { types?: string } | string>
}
const entries = Object.values(publicExports).flatMap(entry =>
  typeof entry === 'object' && entry.types ? [basename(entry.types, declarationExtension)] : [])

function prepareOutput(flavor: Flavor): string {
  const outDir = resolve(packageRoot, `dist-${flavor}`)
  rmSync(outDir, { recursive: true, force: true })
  mkdirSync(outDir, { recursive: true })
  return outDir
}

function writeRuntime(flavor: Flavor, outDir: string): void {
  if (flavor === 'node') {
    copyLoader(flavor, outDir)
    const fallback = new URL('./rust-build/loaders/fallback.cjs', import.meta.url)
    copyFileSync(fallback, resolve(outDir, 'fallback.cjs'))
    const wasm = writeNodeWasm(outDir)
    const data = readFileSync(new URL('./rust-build/platforms.json', import.meta.url), 'utf8')
    const abi = JSON.stringify({ domain: slug, version: nativeAbi, wasm,
      binary: nodeOnly ? edgeWasmFilename : `../dist-edge/${edgeWasmFilename}` })
    writeFileSync(resolve(outDir, 'platforms.js'), `export const expectedAbi = ${abi}\nexport default ${data}`)
    return
  }
  if (flavor === 'edge-light') {
    writeEdgeLightRuntime(outDir)
    return
  }
  if (!hasWasm) {
    writeFileSync(resolve(outDir, 'runtime.js'), 'export {}\n')
    if (flavor === 'web') writeFileSync(resolve(outDir, 'web-sync.js'), 'export {}\n')
    return
  }
  if (flavor === 'edge') {
    writeEdgeRuntime(outDir)
    return
  }
  writeWebRuntime(outDir)
}

function writeNodeWasm(outDir: string): string | undefined {
  const encoders = "import { TextDecoder, TextEncoder } from 'node:util'\n"
  const absent = 'export const initSync = undefined, wasmFinalizersAvailable = false'
  const glue = hasWasm ? encoders + withDefaultWasmInput(precompiledGlue(), 'undefined') : absent
  writeFileSync(resolve(outDir, 'sdk.js'), glue)
  const binary = hasWasm ? readFileSync(wasmPath) : undefined
  const embedded = binary ? compressed(binary) : ''
  writeFileSync(resolve(outDir, 'embedded.cjs'), `module.exports = '${embedded}'\n`)
  if (!binary) return
  if (nodeOnly) copyFileSync(wasmPath, resolve(outDir, edgeWasmFilename))
  return createHash('sha256').update(binary).digest('hex')
}

function writeWebRuntime(outDir: string): void {
  // Protocol entry points read metadata during module evaluation. A sibling
  // import with top-level await cannot order those reads. Only core needs
  // async initialization and its consumers wait for the public entry.
  const core = slug === 'core'
  if (core) {
    copyLoader('web', outDir)
  } else {
    writeFileSync(resolve(outDir, 'runtime.js'), "export { installedWasm } from './web-sync.js'\n")
    const sync = readFileSync(new URL('./rust-build/loaders/web-sync.mjs', import.meta.url), 'utf8')
    const source = sync.replace('rust-runtime/index.js', `rust-runtime/index${entryExtension}`)
    writeFileSync(resolve(outDir, 'web-sync.js'), source)
  }
  // Use the same gzip bytes in both formats. Bare Rollup cannot import a CJS or JSON payload.
  const embeddedBytes = core
    ? "(await import('./wasm-bytes.js')).inflateWasmBytes()"
    : "(await import('./wasm-bytes.js')).decodeWasmBytes()"
  writeFileSync(resolve(outDir, 'sdk.js'), withDefaultWasmInput(readWasmGlue(), embeddedBytes))
  const wasmBytes = core ? compressed(readFileSync(wasmPath)) : readFileSync(wasmPath).toString('base64')
  const template = readFileSync(new URL('./rust-build/loaders/wasm-bytes.mjs', import.meta.url), 'utf8')
  writeFileSync(resolve(outDir, 'wasm-bytes.js'), template.replace('__SDK_WASM_BASE64__', wasmBytes))
}

function writeEdgeRuntime(outDir: string): void {
  // Wrangler can preserve module filenames when combining independent packages.
  const template = readFileSync(new URL('./rust-build/loaders/edge.mjs', import.meta.url), 'utf8')
  const glue = readWasmGlue()
  writeFileSync(resolve(outDir, 'runtime.js'), template.replace('./sdk_bg.wasm', `./${edgeWasmFilename}`))
  const wasmInput = `new URL('${edgeWasmFilename}', import.meta.url)`
  writeFileSync(resolve(outDir, 'sdk.js'), withDefaultWasmInput(glue, wasmInput))
  copyFileSync(wasmPath, resolve(outDir, edgeWasmFilename))
}

function writeEdgeLightRuntime(outDir: string): void {
  const runtime = resolve(outDir, 'runtime.js')
  if (!hasWasm) {
    const message = `Missing Rust WASM for ${slug} on edge-light. Build the Rust artifacts before packaging.`
    writeFileSync(runtime, `throw new Error(${JSON.stringify(message)})\n`)
    return
  }

  const patchedGlue = precompiledGlue()
  const wasmImport = `import precompiledWasmModule from './${edgeWasmFilename}?module'\n`
  writeFileSync(resolve(outDir, 'sdk.js'), wasmImport + 'export { precompiledWasmModule }\n' +
    withDefaultWasmInput(patchedGlue, 'precompiledWasmModule'))
  const template = readFileSync(new URL('./rust-build/loaders/edge-light.mjs', import.meta.url), 'utf8')
  writeFileSync(runtime, template.replace('__SDK_PACKAGE__', slug))
  copyFileSync(wasmPath, resolve(outDir, edgeWasmFilename))
}

function precompiledGlue(): string {
  const glue = readWasmGlue()
  // wasm-bindgen 0.2.130 tests instanceof before compiling bytes. Both hosts can pass a
  // precompiled module from another realm, which WebAssembly.Instance accepts directly.
  const syncInstantiation = `    if (!(module instanceof WebAssembly.Module)) {
        module = new WebAssembly.Module(module);
    }
    const instance = new WebAssembly.Instance(module, imports);`
  if (!glue.includes(syncInstantiation)) {
    throw new Error(`Missing wasm-bindgen initSync instantiation for ${slug}`)
  }
  return glue.replace(syncInstantiation, '    const instance = new WebAssembly.Instance(module, imports);')
}

function withDefaultWasmInput(glue: string, expression: string): string {
  if (!glue.includes(defaultWasmUrl)) throw new Error(`Missing wasm-bindgen default module URL for ${slug}`)
  return glue.replace(defaultWasmUrl, expression)
}

function readWasmGlue(): string {
  const glue = readFileSync(resolve(wasmStage, 'sdk.js'), 'utf8')
  // Capture the same capability used by the generated registries, before any loader runs.
  const declaration = "export const wasmFinalizersAvailable = typeof FinalizationRegistry === 'function'\n"
  return declaration + glue.replaceAll("typeof FinalizationRegistry === 'undefined'", '!wasmFinalizersAvailable')
}

function copyLoader(flavor: Flavor, outDir: string): void {
  const template = new URL(`./rust-build/loaders/${flavor}.mjs`, import.meta.url)
  const runtimeExtension = flavor === 'node' ? entryExtension : '.js'
  const output = resolve(outDir, `runtime${runtimeExtension}`)
  if (flavor === 'node' && slug === 'core') {
    writeCoreNodeLoader(template, outDir, output)
    return
  }
  if (!nodeOnly) {
    copyFileSync(template, output)
    return
  }
  const source = readFileSync(template, 'utf8')
  writeFileSync(output, source.replace('internal/rust-runtime/index.js', 'internal/rust-runtime/index.mjs'))
}

function writeCoreNodeLoader(template: URL, outDir: string, output: string): void {
  const encoder = new URL('./rust-build/loaders/node-context-utf16.mjs', import.meta.url)
  copyFileSync(encoder, resolve(outDir, 'context-utf16.js'))
  const source = readFileSync(template, 'utf8')
  const install = "installRustRuntime('native', addon)"
  if (!source.includes(install)) throw new Error('Missing Native install hook for Core context encoding')
  writeFileSync(output, "import { encodeContextUtf16 } from './context-utf16.js'\n" +
    source.replace(install, "installRustRuntime('native', addon, undefined, encodeContextUtf16)"))
}

for (const flavor of flavors) {
  if (clean) {
    rmSync(resolve(packageRoot, `dist-${flavor}`), { recursive: true, force: true })
    continue
  }
  const outDir = prepareOutput(flavor)
  writeRuntime(flavor, outDir)
  if (nodeOnly && flavor !== 'node') continue
  for (const entry of entries) {
    const filename = entry + entryExtension
    const wrapper = `import './runtime${entryExtension}'\nexport * from '../dist/${filename}'\n`
    writeFileSync(resolve(outDir, filename), wrapper)
  }
}

if (clean) {
  for (const directory of ['dist', 'artifacts']) {
    rmSync(resolve(packageRoot, directory), { recursive: true, force: true })
  }
}

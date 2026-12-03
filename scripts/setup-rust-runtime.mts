import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { basename, resolve } from 'node:path'
import { runtimePackage } from './rust-build/common.mts'

type Flavor = 'node' | 'edge' | 'web'
const [slug = 'core', option, ...rest] = process.argv.slice(2)
if ((option !== undefined && option !== '--clean') || rest.length > 0) {
  throw new Error('Usage: setup-rust-runtime.mts [package] [--clean]')
}
const { root: packageRoot, wasmStage, edgeWasmFilename, nativeAbi, nodeOnly } = runtimePackage(slug)
const flavors: readonly Flavor[] = nodeOnly ? ['node', 'web'] : ['node', 'edge', 'web']
const entryExtension = nodeOnly ? '.mjs' : '.js'
const declarationExtension = nodeOnly ? '.d.mts' : '.d.ts'
const clean = option === '--clean'
const wasmPath = resolve(wasmStage, 'sdk_bg.wasm')
const hasWasm = existsSync(wasmPath)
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
    const data = readFileSync(new URL('./rust-build/platforms.json', import.meta.url), 'utf8')
    const abi = JSON.stringify({ domain: slug, version: nativeAbi })
    writeFileSync(resolve(outDir, 'platforms.js'), `export const expectedAbi = ${abi}\nexport default ${data}`)
    return
  }
  if (!hasWasm) {
    writeFileSync(resolve(outDir, 'runtime.js'), 'export {}\n')
    return
  }
  if (flavor === 'edge') {
    writeEdgeRuntime(outDir)
    return
  }
  copyLoader(flavor, outDir)
  writeFileSync(resolve(outDir, 'sdk.js'), readWasmGlue())
  const wasmBytes = readFileSync(wasmPath).toString('base64')
  writeFileSync(resolve(outDir, 'wasm-bytes.js'), `export default '${wasmBytes}'\n`)
}

function writeEdgeRuntime(outDir: string): void {
  // Wrangler can preserve module filenames when combining independent packages.
  const template = readFileSync(new URL('./rust-build/loaders/edge.mjs', import.meta.url), 'utf8')
  const glue = readWasmGlue()
  const defaultUrl = "new URL('sdk_bg.wasm', import.meta.url)"
  if (!glue.includes(defaultUrl)) throw new Error(`Missing wasm-bindgen default module URL for ${slug}`)
  writeFileSync(resolve(outDir, 'runtime.js'), template.replace('./sdk_bg.wasm', `./${edgeWasmFilename}`))
  writeFileSync(resolve(outDir, 'sdk.js'), glue.replace(defaultUrl, `new URL('${edgeWasmFilename}', import.meta.url)`))
  copyFileSync(wasmPath, resolve(outDir, edgeWasmFilename))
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
  if (!nodeOnly) {
    copyFileSync(template, output)
    return
  }
  const source = readFileSync(template, 'utf8')
  writeFileSync(output, source.replace('internal/rust-runtime/index.js', 'internal/rust-runtime/index.mjs'))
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

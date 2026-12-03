import { createHash } from 'node:crypto'
import { readdirSync, readFileSync } from 'node:fs'
import { extname, join } from 'node:path'
import { runPackedCommand as run } from '../packed-command.mts'

export function verifyWorkerBundle(wrangler: string, consumer: string, expectedWasm?: readonly string[]): string {
  const bundle = join(consumer, 'bundle')
  run(process.execPath, [wrangler, 'deploy', '--dry-run', '--outdir', bundle, '--config', 'wrangler.jsonc'], consumer)
  const outputs = readdirSync(bundle, { recursive: true, encoding: 'utf8' })
  const wasm = outputs.filter(path => extname(path) === '.wasm')
  if (wasm.length === 0 || outputs.some(path => extname(path) === '.node')) {
    throw new Error(`Worker bundle should contain WASM and exclude native addons: ${JSON.stringify(outputs)}`)
  }
  if (expectedWasm !== undefined) assertDistinctWasm(wasm.map(path => join(bundle, path)), expectedWasm)
  for (const path of outputs.filter(path => ['.js', '.mjs'].includes(extname(path)))) {
    const source = readFileSync(join(bundle, path), 'utf8')
    if (source.includes('@alvin0/ai-agent-sdk-core-native-') || source.includes('node:module')) {
      throw new Error(`Worker bundle contains native package resolution: ${path}`)
    }
  }
  return bundle
}

function digest(path: string): string {
  return createHash('sha256').update(readFileSync(path)).digest('hex')
}

function assertDistinctWasm(actualPaths: readonly string[], expectedPaths: readonly string[]): void {
  const expected = new Set(expectedPaths.map(digest))
  const actual = new Set(actualPaths.map(digest))
  if (expected.size !== expectedPaths.length || actualPaths.length !== expectedPaths.length
    || actual.size !== expected.size || [...expected].some(hash => !actual.has(hash))) {
    throw new Error(`Worker WASM assets do not match ${expectedPaths.length} distinct installed modules. `
      + `Emitted assets: ${JSON.stringify(actualPaths)}`)
  }
}

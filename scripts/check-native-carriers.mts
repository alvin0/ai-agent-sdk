import { readFileSync, readdirSync } from 'node:fs'
import { resolve } from 'node:path'
import { corePackage, execute, nativePrefix, platforms } from './rust-build/common.mts'

const directory = resolve(process.argv[2] ?? 'native-artifacts')
const { version } = JSON.parse(readFileSync(resolve(corePackage, 'package.json'), 'utf8')) as { version: string }
const expected = new Map(platforms.map(platform => [nativePrefix + platform.suffix, platform]))
const entries = readdirSync(directory).filter(name => name.endsWith('.tgz'))

function verifyTarball(filename: string): void {
  const path = resolve(directory, filename)
  const manifest = JSON.parse(execute('tar', ['-xzOf', path, 'package/package.json'])) as {
    name: string
    version: string
    os: string[]
    cpu: string[]
    libc?: string[]
  }
  const platform = expected.get(manifest.name)
  if (!platform || manifest.version !== version
    || manifest.os.join() !== platform.os || manifest.cpu.join() !== platform.cpu
    || manifest.libc?.join() !== platform.libc) {
    throw new Error(`Unexpected manifest in ${filename}`)
  }
  const files = execute('tar', ['-tzf', path]).trim().split(/\r?\n/).sort()
  if (files.join() !== 'package/LICENSE,package/package.json,package/sdk.node') {
    throw new Error(`Unexpected contents in ${filename}: ${files.join(', ')}`)
  }
  expected.delete(manifest.name)
}

for (const entry of entries) verifyTarball(entry)
if (expected.size) throw new Error(`Missing native carriers: ${[...expected.keys()].join(', ')}`)

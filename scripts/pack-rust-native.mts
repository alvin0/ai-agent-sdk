import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { resolve } from 'node:path'
import { corePackage, nativePlatform, nativePrefix, npm, workspace } from './rust-build/common.mts'

const args = process.argv.slice(2)
if (!args[0] || args.length > 2) throw new Error('Usage: pack-rust-native.mts <output-directory> [target]')
const output = resolve(args[0])
const { suffix, os, cpu, libc } = nativePlatform(args[1])
const { version, optionalDependencies } = JSON.parse(readFileSync(resolve(corePackage, 'package.json'), 'utf8')) as {
  version: string
  optionalDependencies: Record<string, string>
}
const source = resolve(workspace, 'rust/npm', suffix)
const manifest = JSON.parse(readFileSync(resolve(source, 'package.json'), 'utf8')) as {
  name: string
  version: string
  os: string[]
  cpu: string[]
  libc?: string[]
}

function checkCarrier(): void {
  if (manifest.version !== version || manifest.name !== nativePrefix + suffix
    || optionalDependencies[manifest.name] !== 'workspace:*') {
    throw new Error(`Native carrier ${manifest.name} does not match core@${version}`)
  }
  if (manifest.os.join() !== os || manifest.cpu.join() !== cpu || manifest.libc?.join() !== libc) {
    throw new Error(`Native carrier platform metadata does not match ${suffix}`)
  }
}

checkCarrier()
mkdirSync(output, { recursive: true })
const stage = mkdtempSync(resolve(tmpdir(), 'sdk-native-'))
try {
  writeFileSync(resolve(stage, 'package.json'), `${JSON.stringify(manifest, null, 2)}\n`)
  copyFileSync(resolve(source, 'sdk.node'), resolve(stage, 'sdk.node'))
  copyFileSync(resolve(corePackage, 'LICENSE'), resolve(stage, 'LICENSE'))
  const packed = npm(['pack', '--ignore-scripts', '--pack-destination', output], stage)
  process.stdout.write(resolve(output, packed.trim()) + '\n')
} finally {
  rmSync(stage, { recursive: true, force: true })
}

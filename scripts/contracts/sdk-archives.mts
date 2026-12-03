import { existsSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { runtimePackage } from '../rust-build/common.mts'

/** Resolve the production pnpm archive for this checkout's package name and version. */
export function packedSdkArchive(directory: string, slug: string): string {
  const path = join(runtimePackage(slug).root, 'package.json')
  const { name, version } = JSON.parse(readFileSync(path, 'utf8')) as { name: string; version: string }
  const archive = resolve(directory, `${name.replace(/^@/, '').replaceAll('/', '-')}-${version}.tgz`)
  if (!existsSync(archive)) throw new Error(`Missing SDK archive: ${archive}`)
  return archive
}

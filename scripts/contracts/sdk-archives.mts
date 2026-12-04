import { existsSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { workspace } from '../rust-build/common.mts'

/** Resolve the production pnpm archive for this checkout's package name and version. */
export function packedSdkArchive(directory: string, slug: string): string {
  if (!/^[a-z0-9-]+$/.test(slug)) throw new Error(`Invalid SDK package slug: ${slug}`)
  const path = join(workspace, 'packages', slug, 'package.json')
  const { name, version } = JSON.parse(readFileSync(path, 'utf8')) as { name: string; version: string }
  const archive = resolve(directory, `${name.replace(/^@/, '').replaceAll('/', '-')}-${version}.tgz`)
  if (!existsSync(archive)) throw new Error(`Missing SDK archive: ${archive}`)
  return archive
}

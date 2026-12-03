import { existsSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import type { WorkspacePackage } from '../package-policy.mts'
import { nativePrefix, platforms, runtimePackages } from './common.mts'

const runtimeConsumers = new Set(runtimePackages.map(pkg => `@alvin0/ai-agent-sdk-${pkg.slug}`))
const carriers = new Map(platforms.map(platform => [nativePrefix + platform.suffix, platform]))

export function nativeCarrierErrors(workspaceRoot: string, pkg: WorkspacePackage): readonly string[] {
  const { name, optionalDependencies } = pkg.manifest
  const dependencySections = [pkg.manifest.dependencies, pkg.manifest.peerDependencies, pkg.manifest.devDependencies]
  const misplaced = dependencySections.flatMap(section =>
    Object.keys(section ?? {}).filter(dependency => dependency.startsWith(nativePrefix)))
  const errors = misplaced.map(dependency => `${name}: native carrier must be optional: ${dependency}`)

  for (const [dependency, specifier] of Object.entries(optionalDependencies ?? {})) {
    if (!dependency.startsWith(nativePrefix)) continue
    if (!runtimeConsumers.has(name) || !carriers.has(dependency) || specifier !== 'workspace:*') {
      errors.push(`${name}: unauthorized native carrier declaration ${dependency}@${specifier}`)
    }
  }
  return [...errors, ...carrierVersionErrors(resolve(workspaceRoot, 'rust/npm'), pkg)]
}

function carrierVersionErrors(directory: string, pkg: WorkspacePackage): readonly string[] {
  const { name, version, optionalDependencies } = pkg.manifest
  if (!runtimeConsumers.has(name) || !existsSync(directory)) return []
  const errors: string[] = []
  for (const [dependency, platform] of carriers) {
    const path = resolve(directory, platform.suffix, 'package.json')
    if (optionalDependencies?.[dependency] !== 'workspace:*' || !matchesVersion(path, dependency, version)) {
      errors.push(`${name}: missing lockstep native carrier ${dependency}`)
    }
  }
  return errors
}

function matchesVersion(path: string, name: string, version: string | undefined): boolean {
  if (!existsSync(path)) return false
  const manifest = JSON.parse(readFileSync(path, 'utf8')) as { name?: string; version?: string }
  return manifest.name === name && manifest.version === version
}

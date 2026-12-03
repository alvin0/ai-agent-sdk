import type { FileSystemAccess, FileSystemEntry } from './entries.ts'
import type { SandboxRustRuntime } from './internal/rust-runtime/index.ts'
import { comparablePath, normalizePath, pathDepth } from './path.ts'
import type { GrantLayer, GrantOrigin } from './roots.ts'

const ACCESS: readonly FileSystemAccess[] = ['deny', 'read', 'write']
const ORIGINS: readonly GrantOrigin[] = ['mode', 'protected', 'entry', 'restriction', 'approval']

const MAX_PLAN_LAYERS = 1_024
const MAX_PATH_UNITS = 4_096
const MAX_PLAN_UNITS = 262_144

interface GrantInputs {
  readonly standing: readonly GrantLayer[]
  readonly restrictions: readonly FileSystemEntry[]
  readonly approvals: readonly GrantLayer[]
}

export function runtimeGrantLayers(
  runtime: SandboxRustRuntime, inputs: GrantInputs, baseline: FileSystemAccess,
): readonly GrantLayer[] | undefined {
  const { standing, restrictions, approvals } = inputs
  if (standing.length + restrictions.length + approvals.length > MAX_PLAN_LAYERS) return undefined
  const base = ACCESS.indexOf(baseline)
  if (base < 0) return undefined
  const all = [...standing, ...asRestrictions(restrictions), ...approvals]
  const paths = [...new Set(all.map(layer => layer.path))]
  if (paths.some(path => path.length > MAX_PATH_UNITS)) return undefined
  const ids = new Map(paths.map((path, index) => [path, index]))
  const boundaries = boundaryIds(paths, ids, restrictions.length > 0)
  const keys = paths.map(comparablePath)
  const units = keyUnits(keys)
  if (units === undefined) return undefined
  const words = [paths.length, standing.length, restrictions.length, approvals.length]
  const lexical = lexicalRanks(paths)
  paths.forEach((path, index) => {
    words.push(boundaries[index] ?? index, pathDepth(path), lexical[index]!, keys[index]!.length)
  })
  for (const layer of all) {
    const access = ACCESS.indexOf(layer.access)
    if (access < 0) return undefined
    words.push(ids.get(layer.path)!, access, ORIGINS.indexOf(layer.origin))
  }
  return materialize(paths, runtime.sandboxGrantPlan(Uint32Array.from(words), units, base))
}

function asRestrictions(restrictions: readonly FileSystemEntry[]): GrantLayer[] {
  return restrictions.map(entry => ({ ...entry, origin: 'restriction' }))
}

function boundaryIds(paths: string[], ids: Map<string, number>, needed: boolean): number[] {
  if (!needed) return []
  return paths.map(path => {
    const normalized = normalizePath(path)
    const existing = ids.get(normalized)
    if (existing !== undefined) return existing
    const added = paths.push(normalized) - 1
    ids.set(normalized, added)
    return added
  })
}

function keyUnits(keys: readonly string[]): Uint16Array | undefined {
  const size = keys.reduce((total, key) => total + key.length, 0)
  if (size > MAX_PLAN_UNITS || keys.some(key => key.length > MAX_PATH_UNITS)) return undefined
  const units = new Uint16Array(size)
  let offset = 0
  for (const key of keys) {
    for (let index = 0; index < key.length; index++) units[offset++] = key.charCodeAt(index)
  }
  return units
}

function lexicalRanks(paths: readonly string[]): Uint32Array {
  const sorted = paths.map((_, index) => index).sort((left, right) => paths[left]!.localeCompare(paths[right]!))
  const ranks = new Uint32Array(paths.length)
  let previous: string | undefined
  let rank = 0
  for (const index of sorted) {
    const path = paths[index]!
    if (previous !== undefined && previous.localeCompare(path) !== 0) rank++
    ranks[index] = rank
    previous = path
  }
  return ranks
}

function materialize(paths: readonly string[], plan: Uint32Array): readonly GrantLayer[] {
  const layers: GrantLayer[] = []
  for (let index = 0; index < plan.length; index += 3) {
    layers.push(Object.freeze({
      path: paths[plan[index]!]!,
      access: ACCESS[plan[index + 1]!]!,
      origin: ORIGINS[plan[index + 2]!]!,
    }))
  }
  return Object.freeze(layers)
}


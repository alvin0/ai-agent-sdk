import { accessFor, orderEntries } from './entries.ts'
import type { FileSystemAccess, FileSystemEntry } from './entries.ts'
import { containsPath, pathDepth } from './path.ts'
import type { GrantLayer, GrantOrigin } from './roots.ts'

const ORIGIN_RANK: Readonly<Record<GrantOrigin, number>> = Object.freeze({
  mode: 0, protected: 1, entry: 2, restriction: 3, approval: 4,
})

const ACCESS_RANK: Readonly<Record<FileSystemAccess, number>> = Object.freeze({
  deny: 0, read: 1, write: 2,
})

function narrower(left: FileSystemAccess, right: FileSystemAccess): FileSystemAccess {
  return ACCESS_RANK[left] <= ACCESS_RANK[right] ? left : right
}

function collapseLayers(
  proposed: readonly GrantLayer[], baseline: FileSystemAccess,
): GrantLayer[] {
  const sorted = [...proposed].sort((left, right) =>
    pathDepth(left.path) - pathDepth(right.path)
    || ORIGIN_RANK[left.origin] - ORIGIN_RANK[right.origin]
    || left.path.localeCompare(right.path))
  const lastAtPath = new Map<string, number>()
  sorted.forEach((layer, index) => lastAtPath.set(layer.path, index))
  const kept: GrantLayer[] = []
  sorted.forEach((layer, index) => {
    if (lastAtPath.get(layer.path) === index
      && accessInLayers(layer.path, kept, baseline) !== layer.access) {
      kept.push(Object.freeze(layer))
    }
  })
  return kept
}

export function compatibleGrantLayers(
  proposed: GrantLayer[], baseline: FileSystemAccess,
  restrictions: () => readonly FileSystemEntry[], approvals: () => readonly GrantLayer[],
): readonly GrantLayer[] {
  const standing = collapseLayers(proposed, baseline)
  const kept = intersectRestrictions(standing, restrictions(), baseline)
  return Object.freeze(collapseLayers([...kept, ...approvals()], baseline))
}

export function accessInLayers(
  target: string,
  layers: readonly GrantLayer[],
  baseline: FileSystemAccess,
): FileSystemAccess {
  let effective = baseline
  for (const layer of layers) {
    if (containsPath(layer.path, target)) effective = layer.access
  }
  return effective
}

function intersectRestrictions(
  kept: GrantLayer[], restrictions: readonly FileSystemEntry[], baseline: FileSystemAccess,
): GrantLayer[] {
  // A request is an intersection, not another last-wins grant list. Recompute
  // every boundary named by either side so a broad request restriction also
  // survives narrower standing grants nested beneath it.
  if (restrictions.length > 0) {
    const boundaries = orderEntries([
      ...kept.map(layer => ({ path: layer.path, access: layer.access })),
      ...restrictions,
    ]).map(entry => entry.path)
    const distinctBoundaries = [...new Set(boundaries)]
    const intersected: GrantLayer[] = []
    for (const path of distinctBoundaries) {
      const access = narrower(
        accessInLayers(path, kept, baseline),
        accessFor(path, restrictions, 'write'),
      )
      if (accessInLayers(path, intersected, baseline) !== access) {
        intersected.push(Object.freeze({ path, access, origin: 'restriction' }))
      }
    }
    kept = intersected
  }

  return kept
}

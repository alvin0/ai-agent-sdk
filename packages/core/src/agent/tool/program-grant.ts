import { arrayData, boundedText, objectValue, ownData } from '../../capability/common/data.ts'
import type { ToolDefinition } from './definition.ts'
import type { ToolCatalog } from './registry.ts'

export type GrantEntry = string | { readonly source: string }
export type GrantAllow = readonly GrantEntry[]
export const sourceOfTool = new WeakMap<ToolDefinition, string>()
export const codeModeSourceIds = Symbol('code mode source ids')
export const codeModeRoleTools = Symbol('code mode role tools')
export const grantConstraints = Symbol('program grant constraints')
export interface GrantScope {
  readonly allow: GrantAllow
  readonly [grantConstraints]?: readonly GrantAllow[]
}

export function captureAllow(value: unknown): GrantAllow {
  return Object.freeze(arrayData(value, 64).map(entry => {
    if (typeof entry === 'string' && entry.length > 0) return entry
    const selector = objectValue(entry)
    if (Reflect.ownKeys(selector).length !== 1) throw new TypeError('Expected a single source selector in allow')
    return Object.freeze({ source: boundedText(ownData(selector, 'source'), 256) })
  }))
}

export function mayNarrow(entry: GrantEntry, base: GrantAllow): boolean {
  if (typeof entry === 'string') return base.includes(entry) || base.some(item => typeof item !== 'string')
  return base.some(item => typeof item !== 'string' && item.source === entry.source)
}

function matches(entries: GrantAllow, name: string, source: string | undefined): boolean {
  return entries.some(entry => typeof entry === 'string' ? entry === name : entry.source === source)
}

function toolsBySource(catalog: ToolCatalog | undefined) {
  const groups = new Map<string, ToolDefinition[]>()
  for (const name of catalog?.names() ?? []) {
    const tool = catalog?.get(name)
    const source = tool && sourceOfTool.get(tool)
    if (!tool || !source) continue
    const group = groups.get(source)
    if (group) group.push(tool)
    else groups.set(source, [tool])
  }
  return groups
}

function* expand(entries: GrantAllow, catalog: ToolCatalog | undefined) {
  let sources: ReturnType<typeof toolsBySource> | undefined
  for (const entry of entries) {
    if (typeof entry === 'string') yield [entry, catalog?.get(entry)] as const
    else {
      sources ??= toolsBySource(catalog)
      for (const tool of sources.get(entry.source) ?? []) yield [tool.name, tool] as const
    }
  }
}

/** Literal order comes from the grant, source order from the effective catalog.
 * Capture the very definition that proved membership, including during session and role intersection. */
export function resolveGrant(grant: GrantScope, catalog: ToolCatalog | undefined,
  programs: ReadonlySet<string>, candidate?: string) {
  const tools = new Map<string, ToolDefinition | undefined>()
  const candidates = candidate === undefined ? expand(grant.allow, catalog)
    : [[candidate, catalog?.get(candidate)]] as const
  const scopes = [grant.allow, ...grant[grantConstraints] ?? []]
  for (const [name, tool] of candidates) {
    if (programs.has(name)) continue
    const source = tool && sourceOfTool.get(tool)
    if (scopes.every(entries => matches(entries, name, source))) tools.set(name, tool)
  }
  return tools
}

export function grantSizeError(size: number) {
  if (size > 256) return { code: 'PROGRAM_GRANT_TOO_LARGE',
    message: `Program grant resolved to ${size} tools (maximum 256)` }
  return undefined
}

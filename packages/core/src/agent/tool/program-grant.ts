import { isTopLevelControl } from '../mode/control-tools.ts'
import { isGeneratedControl } from './generated-control.ts'
import { arrayData, boundedText, objectValue, ownData } from '../../capability/common/data.ts'
import type { ToolDefinition } from './definition.ts'
import type { ToolCatalog } from './registry.ts'

export type GrantEntry = string | { readonly source: string }
export type GrantAllow = readonly GrantEntry[]
export const sourceOfTool = new WeakMap<ToolDefinition, string>()
export const codeModeSourceIds = Symbol('code mode source ids')
export const codeModeRoleTools = Symbol('code mode role tools')
export const grantConstraints = Symbol('program grant constraints')
export const inheritedHidden = Symbol('agent code-only grant')
export interface GrantScope {
  readonly [inheritedHidden]?: GrantAllow
  readonly allow: GrantAllow
  readonly [grantConstraints]?: readonly GrantAllow[]
}

const defaultSelectors = new WeakSet<object>()

export function defaultSource(source: string) {
  const selector = Object.freeze({ source })
  defaultSelectors.add(selector)
  return selector
}

const inherited = new WeakSet<object>()

export function inheritedAllow(entries: GrantAllow): GrantAllow {
  const allow = Object.freeze([...entries])
  inherited.add(allow)
  return allow
}

export function captureAllow(value: unknown): GrantAllow {
  if (Array.isArray(value) && inherited.has(value)) return value
  return Object.freeze(arrayData(value, 64).map(entry => {
    if (typeof entry === 'string' && entry.length > 0) {
      if (isTopLevelControl(entry)) throw new TypeError('Cannot grant top-level control ' + entry)
      return entry
    }
    const selector = objectValue(entry)
    if (Reflect.ownKeys(selector).length !== 1) throw new TypeError('Expected a single source selector in allow')
    const source = boundedText(ownData(selector, 'source'), 256)
    return defaultSelectors.has(selector) ? defaultSource(source) : Object.freeze({ source })
  }))
}

export function mayNarrow(entry: GrantEntry, base: GrantAllow): boolean {
  if (typeof entry === 'string') return base.includes(entry) || base.some(item => typeof item !== 'string')
  return base.some(item => typeof item !== 'string' && item.source === entry.source)
}

function matches(entries: GrantAllow, name: string, tool: ToolDefinition | undefined): boolean {
  const source = tool && sourceOfTool.get(tool)
  return entries.some(entry => typeof entry === 'string' ? entry === name
    : entry.source === source && !(defaultSelectors.has(entry) && tool && isGeneratedControl(tool)))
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
    if (programs.has(name) || isTopLevelControl(name)) continue
    if (scopes.every(entries => matches(entries, name, tool))) tools.set(name, tool)
  }
  return tools
}

export function grantSizeError(tools: ReadonlyMap<string, ToolDefinition | undefined>) {
  if (tools.size <= 256) return undefined
  const size = [...tools.values()].filter(tool => tool !== undefined).length
  if (size > 256) return { code: 'PROGRAM_GRANT_TOO_LARGE',
    message: `Program grant resolved to ${size} tools (maximum 256)` }
  return undefined
}

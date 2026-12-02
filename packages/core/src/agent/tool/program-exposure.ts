import type { NativeToolSchema, ToolChoice } from '../../contract/tool.ts'
import { inheritedHidden, resolveGrant, type GrantAllow, type GrantScope } from './program-grant.ts'
import type { ExperimentalProgramGrant } from './nested.ts'
import { FilteredCatalog, type ToolCatalog } from './registry.ts'

function hiddenScope(grant: ExperimentalProgramGrant & GrantScope): GrantScope {
  const inherited = grant[inheritedHidden]
  return inherited ? { allow: inherited } : grant
}

export function validateNativeAllow(allow: GrantAllow | undefined, native: readonly NativeToolSchema[]) {
  const child = native.find(tool => allow?.includes(tool.name))
  if (child) throw new TypeError('Cannot grant native tool ' + child.name + ' to a program')
}

export function validateNativeGrants(grants: readonly ExperimentalProgramGrant[], native: readonly NativeToolSchema[]) {
  for (const grant of grants) validateNativeAllow(grant.allow, native)
}

export function modelToolCatalog(catalog: ToolCatalog | undefined, grants?: readonly ExperimentalProgramGrant[],
  choice?: ToolChoice): ToolCatalog | undefined {
  const scopes = grants?.filter(grant => grant.exposure === 'code-only').map(hiddenScope)
  if (!scopes?.length) return catalog
  const programs = new Set(grants?.map(grant => grant.tool))
  const forced = typeof choice === 'object' && choice.type === 'tool' ? choice.name : undefined
  const hidden = { has(name: string) {
    const matches = scopes.some(scope => resolveGrant(scope, catalog, programs, name).has(name))
    if (matches && name === forced) throw new TypeError('toolChoice names ' + name + ', hidden by code-only exposure')
    return matches
  } }
  if (forced) hidden.has(forced)
  return catalog && new FilteredCatalog(catalog, undefined, hidden)
}

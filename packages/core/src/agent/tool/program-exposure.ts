import type { NativeToolSchema, ToolChoice } from '../../contract/tool.ts'
import { grantConstraints, inheritedHidden, resolveGrant, type GrantAllow, type GrantScope } from './program-grant.ts'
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

function validateChoice(forced: string | undefined, hidden: Pick<ReadonlySet<string>, 'has'>) {
  if (forced && hidden.has(forced)) throw new TypeError('toolChoice names ' + forced + ', hidden by code-only exposure')
}

function snapshotView(catalog: ToolCatalog, scopes: readonly GrantScope[], programs: ReadonlySet<string>,
  forced?: string) {
  const hidden = new Set<string>()
  for (const scope of scopes) {
    for (const name of resolveGrant(scope, catalog, programs).keys()) hidden.add(name)
  }
  validateChoice(forced, hidden)
  return new FilteredCatalog(catalog, undefined, hidden)
}

function usesSource(scope: GrantScope): boolean {
  const bounds = [scope.allow, ...scope[grantConstraints] ?? []]
  return bounds.some(entries => entries.some(entry => typeof entry !== 'string'))
}

class LiveProgramCatalog extends FilteredCatalog {
  constructor(catalog: ToolCatalog, hidden: Pick<ReadonlySet<string>, 'has'>,
    private readonly snapshot: (forced?: string) => FilteredCatalog) {
    super(catalog, undefined, hidden)
  }

  override schemas(choice?: ToolChoice) {
    return this.snapshot(forcedName(choice)).schemas()
  }

  override names() { return this.snapshot().names() }
}

function forcedName(choice?: ToolChoice) {
  return typeof choice === 'object' && choice.type === 'tool' ? choice.name : undefined
}

export function modelToolSchemas(catalog: ToolCatalog | undefined, choice: ToolChoice | undefined) {
  return catalog instanceof LiveProgramCatalog ? catalog.schemas(choice) : catalog?.schemas() ?? []
}

export function modelToolCatalog(catalog: ToolCatalog | undefined, grants: readonly ExperimentalProgramGrant[] = [],
  choice?: ToolChoice): ToolCatalog | undefined {
  const scopes = grants.filter(grant => grant.exposure === 'code-only').map(hiddenScope)
  if (!catalog || !scopes.length) return catalog
  const programs = new Set(grants.map(grant => grant.tool))
  const hidden = { has: (name: string) => scopes.some(scope => resolveGrant(scope, catalog, programs, name).has(name)) }
  const forced = forcedName(choice)
  // Literal membership is independent of registration. Source membership follows the effective catalog.
  if (!scopes.some(usesSource)) return snapshotView(catalog, scopes, programs, forced)
  validateChoice(forced, hidden)
  // Dispatch observes live registrations. Enumeration resolves each grant once for the entire model round.
  return new LiveProgramCatalog(catalog, hidden, name => snapshotView(catalog, scopes, programs, name))
}

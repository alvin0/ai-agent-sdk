import { isTopLevelControl } from '../mode/control-tools.ts'
import { validateNativeAllow } from '../tool/program-exposure.ts'
import { isGeneratedControl } from '../tool/generated-control.ts'
import { codeModeSourceIds, codeModeRoleTools, defaultSource } from '../tool/program-grant.ts'
import { captureSessionCodeMode, resolveCodeMode } from '../tool/code-mode.ts'
import { captureGrantList } from '../tool/nested.ts'
import { captureContextSections } from '../context/section.ts'
import type { ContextSection } from '../context/types.ts'
import { SkillCatalog, createSkillTools, type SkillLookupOptions } from '../skill/index.ts'
import type { AgentDefinition } from './definition.ts'
import type { AgentSessionOptions } from './session/types.ts'
import { ToolRegistry } from '../tool/registry.ts'
import { toolCatalog } from './session/common.ts'

export function sessionContextSections(
  definition: AgentDefinition, options: AgentSessionOptions,
): readonly ContextSection[] | undefined {
  const overrides = captureContextSections(options.contextSections) ?? []
  const base = captureContextSections(definition.contextSections) ?? []
  const merged = [
    ...base.map(section => overrides.find(override => override.id === section.id) ?? section),
    ...overrides.filter(override => !base.some(section => section.id === override.id)),
  ]
  return merged.length === 0 ? undefined : Object.freeze(merged)
}

export function sessionSkills(
  definition: AgentDefinition, options: AgentSessionOptions,
): SkillCatalog | undefined {
  const sources = [...definition.skills, ...options.skills ?? []]
  if (definition.skillIds?.length === 0
    || (sources.length === 0 && (definition.skillIds?.length ?? 0) === 0)) return undefined
  return new SkillCatalog(sources, {
    ...(definition.skillIds === undefined ? {} : { allowedSkillIds: definition.skillIds }),
    maxSkills: definition.skillOptions.maxSkills, maxCatalogBytes: definition.skillOptions.maxDiscoveryBytes,
    ...skillCandidateOptions(options),
  })
}

function skillCandidateOptions(options: AgentSessionOptions) {
  return {
    ...(options.strictSkillCandidates === undefined ? {} : { strictCandidates: options.strictSkillCandidates }),
    ...(options.onSkillDiagnostic === undefined ? {} : { onDiagnostic: options.onSkillDiagnostic }),
  }
}

export function sessionCatalog(
  definition: AgentDefinition, options: AgentSessionOptions, skills: SkillCatalog | undefined,
  lookup: () => SkillLookupOptions,
): ToolRegistry | undefined {
  const skillTools = skills === undefined ? [] : createSkillTools(skills, definition.skillOptions, lookup)
  const access = options.team?.tools === 'reporting' ? 'reporting' as const : 'full' as const
  const teamTools = options.team?.tools === false
    ? [] : options.team?.team.toolsFor(options.team.name ?? definition.id, access) ?? []
  return toolCatalog(definition.tools, options.tools, [...skillTools, ...teamTools])
}

export function teamAttachmentOptions(options: AgentSessionOptions): Record<string, unknown> {
  const team = options.team
  if (team === undefined) return {}
  return {
    ...(team.name === undefined ? {} : { name: team.name }),
    ...(team.description === undefined ? {} : { description: team.description }),
    ...(team.instructions === undefined ? {} : { instructions: team.instructions }),
    ...(team.role === undefined ? {} : { role: team.role }),
    ...(team.tools === undefined ? {} : { tools: team.tools }),
  }
}


// `defaults` excludes generated skill and team tools: a code-only grant must not take them from the model.
function codeModeNames(definition: AgentDefinition, options: AgentSessionOptions & {
  [codeModeSourceIds]?: readonly string[]; [codeModeRoleTools]?: readonly string[]
}, catalog?: ToolRegistry) {
  const role = options[codeModeRoleTools]
  const own = toolCatalog(definition.tools, options.tools)
  return {
    ...role && { role },
    names: catalog?.names() ?? [],
    defaults: [...own?.names().filter(name => !isTopLevelControl(name) && !isGeneratedControl(own.get(name)!)) ?? [],
      ...options[codeModeSourceIds]?.map(defaultSource) ?? []],
  }
}

function withPrograms(options: AgentSessionOptions, programs = options.experimentalPrograms) {
  return programs === undefined ? options
    : Object.freeze({ ...options, experimentalPrograms: captureGrantList(programs) })
}

export function sessionCodeMode(definition: AgentDefinition, options: AgentSessionOptions, catalog?: ToolRegistry) {
  const config = options.experimentalCodeMode ?? definition.experimentalCodeMode
  if (!config) {
    return { options: withPrograms(options), catalog }
  }
  const base = definition.experimentalCodeMode
  if (base && base !== true) validateNativeAllow(base.allow, definition.nativeTools)
  const scoped = captureSessionCodeMode(options.experimentalCodeMode)
  const code = resolveCodeMode(undefined, definition.experimentalCodeMode, scoped,
    codeModeNames(definition, options, catalog))
  if (!code) return { options: withPrograms(options), catalog }
  const registry = catalog ?? new ToolRegistry()
  if (registry.has(code.tool.name) || definition.nativeTools.some(tool => tool.name === code.tool.name)) {
    throw new TypeError('Code mode tool name already exists: ' + code.tool.name)
  }
  const programs = [...options.experimentalPrograms ?? [], code.grant]
  const configured = withPrograms(options, programs)
  registry.register(code.tool)
  return { catalog: registry, options: configured }
}

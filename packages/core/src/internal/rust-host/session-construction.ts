import type { AgentDefinition } from "../../agent/define/definition.ts"
import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentSessionOptions } from "../../agent/define/session-contract.ts"
import { sessionCodeMode, sessionContextSections, teamAttachmentOptions } from "../../agent/define/session-init.ts"
import { captureResumedObjective } from "../../agent/define/session/runtime-memory.ts"
import { SessionLifecycle } from "../../agent/hooks/session.ts"
import { History } from "../../agent/history/history.ts"
import { AgentMemory, type AgentMemorySnapshot } from "../../agent/memory/memory.ts"
import { createSkillTools, SkillCatalog } from "../../agent/skill/index.ts"
import { modelToolCatalog, validateNativeGrants } from "../../agent/tool/program-exposure.ts"
import { ToolRegistry } from "../../agent/tool/registry.ts"
import { systemRandomId } from "../../platform/adapter.ts"
import { attachRuntimeSession } from "./agent-session-runtime-binding.ts"
import { compactionSettings, configureCompactor, type CompactionHost, type CompactionSource }
  from "./session-compaction.ts"
import { captureSessionEntry } from "./run-engine.ts"
import { teamError, type TeamFault } from "./run-team-error.ts"

type Binding = Parameters<typeof attachRuntimeSession>
interface Receiver extends CompactionHost {
  owner: AgentSession
  openHandle: Binding[1]
  openPending: Binding[2]
  configureCompactor: Binding[3]["onConfigure"]
  skillLookup: Parameters<typeof createSkillTools>[2]
  skillCatalog: SkillCatalog | undefined
  catalog: ToolRegistry | undefined
  currentMemory: AgentMemory
}

interface Construction {
  mode: AgentDefinition["mode"] | null
  sections: boolean
  conversationError: TeamFault | null
  history: boolean
  images: boolean
  skills: boolean
  groups: readonly ("defined" | "additional" | "skills" | "team")[]
  teamTools: "full" | "reporting" | null
  programs: boolean
  choice: boolean
  memory: "new" | "instance" | "snapshot"
  attach: boolean
  compaction: CompactionSource
}

interface Setup {
  host: Receiver
  definition: AgentDefinition
  options: AgentSessionOptions
  plan: Construction
}

function resources({ memory, history, team, tools, skills, imageRetention, contextSections }: AgentSessionOptions) {
  const access = team?.tools
  const instance = memory instanceof AgentMemory
  return {
    memory: memory === undefined ? undefined : true, snapshot: memory !== undefined && !instance,
    history: history != null, images: imageRetention !== undefined, extraSections: contextSections !== undefined,
    extraTools: tools !== undefined, extraSkills: skills?.length, team: team != null, teamEnabled: access !== false,
    access: typeof access === "string" ? access : undefined,
  }
}

// Only scalar settings and counts enter the packet. Never serialize a caller's definition, store or tool.
function settings(definition: AgentDefinition, options: AgentSessionOptions) {
  const { mode, id, contextSections, skills, skillIds, tools, toolChoice } = definition
  const scope = options.experimentalCodeMode
  return {
    id: typeof id === "string" ? id : "", mode: typeof mode === "string" ? mode : "",
    broker: options.userInput !== undefined, sections: contextSections?.length !== 0,
    tools: tools?.length !== 0, skills: skills?.length, allowed: skillIds?.length,
    namedChoice: typeof toolChoice === "object", codeMode: scope == null ? undefined : Boolean(scope),
    defaultCodeMode: Boolean(definition.experimentalCodeMode), programs: options.experimentalPrograms !== undefined,
    compaction: compactionSettings(definition, options), ...resources(options),
  }
}

function prepare(host: Receiver, source: AgentDefinition, input: AgentSessionOptions): Setup {
  const { options, plan } = captureSessionEntry<Construction>(input, source, view => settings(source, view))
  const definition = plan.mode ? { ...source, mode: plan.mode } : source
  const { owner } = host
  Object.assign(owner, { definition, runtimeLimits: options.runtimeLimits ?? Object.freeze({}) })
  Object.assign(owner, { contextSections: plan.sections ? sessionContextSections(definition, options) : undefined })
  if (plan.conversationError) throw teamError(plan.conversationError)
  owner.currentConversationId = options.conversationId ?? systemRandomId()
  owner.currentHistory = plan.history ? options.history! : new History(options.historyLimits ?? undefined)
  if (plan.images) owner.currentHistory.configureImageRetention(options.imageRetention!)
  return { host, definition, options, plan }
}

function createSkills({ definition, options, plan }: Setup) {
  if (!plan.skills) return
  const sources = [...definition.skills, ...options.skills ?? []]
  const { skillIds, skillOptions: { maxSkills, maxDiscoveryBytes } } = definition
  const { strictSkillCandidates, onSkillDiagnostic } = options
  return new SkillCatalog(sources, {
    ...skillIds === undefined ? {} : { allowedSkillIds: skillIds },
    maxSkills, maxCatalogBytes: maxDiscoveryBytes,
    ...strictSkillCandidates === undefined ? {} : { strictCandidates: strictSkillCandidates },
    ...onSkillDiagnostic === undefined ? {} : { onDiagnostic: onSkillDiagnostic },
  })
}

function additional(tools: NonNullable<AgentSessionOptions["tools"]>) {
  if (!("names" in tools)) return [...tools]
  const result = []
  const names = tools.names()
  if (!Array.isArray(names)) throw new TypeError("Expected an array")
  for (const name of names) {
    const tool = tools.get(name)
    if (tool !== undefined) result.push(tool)
  }
  return result
}

function generatedTools({ host, definition, options, plan }: Setup) {
  const skills = host.skillCatalog && createSkillTools(host.skillCatalog, definition.skillOptions,
    host.skillLookup.bind(host))
  const team = options.team
  const generated = plan.teamTools && team?.team.toolsFor(team.name ?? definition.id, plan.teamTools)
  return { defined: definition.tools, skills, team: generated }
}

function toolCatalog(setup: Setup) {
  const { options, plan } = setup
  if (!plan.groups.length) return
  const groups = generatedTools(setup)
  let registry: ToolRegistry | undefined
  for (const group of plan.groups) {
    const tools = group === "additional" ? additional(options.tools!) : groups[group]
    if (group !== "additional" && !tools?.length) continue
    registry ??= new ToolRegistry()
    for (const tool of tools!) registry.register(tool)
  }
  return registry
}

function configure(setup: Setup) {
  const { host, definition, options, plan } = setup
  host.skillCatalog = createSkills(setup)
  const catalog = toolCatalog(setup)
  const configured = plan.programs ? sessionCodeMode(definition, options, catalog) : { options, catalog }
  Object.assign(host.owner, { options: configured.options })
  Object.assign(host.owner, { lifecycle: new SessionLifecycle(host.owner) })
  host.catalog = configured.catalog
  const grants = configured.options.experimentalPrograms
  if (grants != null) validateNativeGrants(grants, definition.nativeTools)
  if (plan.choice) modelToolCatalog(host.catalog, grants, definition.toolChoice)
}

function createMemory({ definition, options, plan }: Setup) {
  switch (plan.memory) {
    case "instance": return options.memory as AgentMemory
    case "snapshot": return AgentMemory.fromSnapshot(options.memory as AgentMemorySnapshot, definition.memory)
    case "new": return new AgentMemory(definition.memory.seed, definition.memory)
  }
}

export function initialize(this: Receiver, source: AgentDefinition, input: AgentSessionOptions) {
  const setup = prepare(this, source, input)
  const { definition, options, plan } = setup
  configure(setup)
  this.currentMemory = createMemory(setup)
  if (plan.history) captureResumedObjective(this.currentMemory, this.owner.currentHistory,
    definition.memory.autoCaptureObjective)
  configureCompactor.call(this, plan.compaction)
  attachRuntimeSession(this.owner, this.openHandle, this.openPending.bind(this), {
    onConfigure: this.configureCompactor.bind(this),
  })
  if (plan.attach) options.team!.team.attach(this.owner, teamAttachmentOptions(options))
}

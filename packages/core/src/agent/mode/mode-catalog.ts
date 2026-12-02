import type { AgentMode, AgentRunEvent, DeepState, RunAgentOptions } from './run-agent.ts'
import type { UserInputBroker } from './user-input.ts'
import type { ToolCatalog } from '../tool/registry.ts'
import type { ToolDefinition } from '../tool/definition.ts'
import { markControl } from '../tool/generated-control.ts'
import { readSpillTool } from '../tool/output-budget.ts'
import { userInputTool } from './run-agent-input.ts'
import { combineTools, completionTool } from './run-agent-support.ts'

interface ModeCatalogInput {
  mode: AgentMode
  history: RunAgentOptions['history']
  tools: ToolCatalog | undefined
  spillStore: RunAgentOptions['spillStore']
  broker: UserInputBroker | undefined
}

export function modeCatalog(input: ModeCatalogInput, state: DeepState, emit: (event: AgentRunEvent) => Promise<void>,
  run?: { waitMs: number | undefined; accounting: RunAgentOptions['accounting'] }): ToolCatalog | undefined {
  const { mode, broker, history, tools, spillStore } = input
  const additions: ToolDefinition[] = []
  if (spillStore) additions.push(readSpillTool(spillStore) as ToolDefinition)
  if (mode !== 'basic') {
    additions.push(completionTool(state, history, tools))
    if (broker) additions.push(userInputTool({ mode, broker, state, emit,
      waitMs: run?.waitMs, accounting: run?.accounting }))
  }
  return additions.length ? combineTools(tools, additions.map(markControl)) : tools
}

export function newDeepState(): DeepState {
  return {
    completion: undefined, userAborted: false, unverifiedAnswers: 0, completionInvalidated: undefined,
    draftAnswer: undefined, draftSeq: undefined, orphanMarkerNudged: false, markerCut: false, markerReply: false,
  }
}

/** Compose the same mode controls for schema estimation outside an executing turn. */
export function compactionModeCatalog(input: ModeCatalogInput): ToolCatalog | undefined {
  return modeCatalog(input, newDeepState(), async () => {})
}

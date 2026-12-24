import { agentGlue } from '../mode/glue.ts'
import { defineTool, type ToolDefinition } from '../tool/definition.ts'
import { buildDelegationStrategy, managedLeadInstructions, type ManagedControlsHost } from './managed-controls.ts'
import { parseSpawnTool } from './managed-tool-input.ts'
import { filterToolsByDepth } from './managed-capabilities.ts'
import { progressiveTeamTools } from './managed-lazy-tools.ts'
import { teamSurfacePolicy as policy } from './rust-surface.ts'
import type { JsonValue } from '../../primitives/index.ts'
import type { ContentBlock } from '../../message/index.ts'

export const renderResult = (value: JsonValue | undefined): readonly ContentBlock[] =>
  policy('tools.render', value == null, () => JSON.stringify(value))
type Options = ManagedControlsHost['options']
const hooks = () => ({ policy, defineTool, renderResult, parseSpawnTool, filterToolsByDepth, progressiveTeamTools,
  buildDelegationStrategy, managedLeadInstructions })
export const leadInstructions = (options: Options): string => agentGlue('managedControls', ['modelLead', options],
  hooks())
export const toolFacts = (options: Options): { eager: boolean; protected: boolean } =>
  agentGlue('managedControls', ['facts', options], hooks())
export type Metadata = Pick<ToolDefinition<any>, 'name' | 'description' | 'parameters' | 'budgetExempt'>
export function parseModel<T>(kind: string, raw: unknown, options?: { full?: boolean; sender?: string;
  targets?: () => string[] }): T {
  return agentGlue('managedControls', ['parse', kind, raw, options], hooks())
}
export function controlTools(host: ManagedControlsHost): readonly ToolDefinition<any>[] {
  return agentGlue('managedControls', ['lean', host], hooks())
}

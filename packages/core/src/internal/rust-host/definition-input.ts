import type { AgentDefinitionInput } from '../../agent/define/definition.ts'

// Read only the public definition fields. The detached envelope also carries
// opaque options (callbacks, schemas, iterables) for richer definitions.
export function definitionInput(input: AgentDefinitionInput) {
  const {
    id, name, description, provider, model, effort, instructions, mode, maxTurns, maxToolCalls,
    maxTokens, contextWindow, commentary, inputModalities, tools, nativeTools, skills, skillIds,
    skillOptions, contextSections, toolChoice, outputFormat, memory, compaction, providerOptions,
    experimentalCodeMode,
  } = input
  const snapshot = {
    id, name, description, provider, model, effort, instructions, mode, maxTokens, contextWindow,
    maxTurns, maxToolCalls, commentary, inputModalities, tools, nativeTools, skills, skillIds,
    skillOptions, contextSections, toolChoice, outputFormat, memory, compaction, providerOptions,
    experimentalCodeMode,
  }
  return [snapshot, scalarFields(snapshot)]
}

// NUL-separated name/value pairs. A non-representable value leaves the full
// snapshot intact. Never stringify a host object or call its conversion hooks.
function scalarFields(snapshot: object): string | undefined {
  const pairs: string[] = []
  for (const [key, value] of Object.entries(snapshot) as [string, unknown][]) {
    if (value === undefined) continue
    if (typeof value === 'string' && !value.includes('\0')) pairs.push(key, 's' + value)
    else if (typeof value === 'boolean') pairs.push(key, value ? 'true' : 'false')
    else return undefined
  }
  return pairs.join('\0')
}

import type { CopilotEndpoint } from '../../packages/provider-copilot/src/catalog-types.ts'
import { decisionSampleModel } from '../../scripts/decision-sample-model.mts'

export interface CopilotLiveSettings {
  readonly [name: string]: string | undefined
  readonly COPILOT_RESPONSES_MODEL?: string
  readonly COPILOT_CHAT_MODEL?: string
  readonly COPILOT_CHAT_NON_OPENAI_MODEL?: string
}

export interface CopilotCatalogRow {
  readonly id: string
  readonly kind: string | undefined
  readonly vendor: unknown
  readonly family: unknown
  readonly endpoints: readonly unknown[] | undefined
  readonly supportsResponses: unknown
  readonly reasoningEffort: unknown
  readonly policy: unknown
}

type Selection =
  | { readonly kind: 'selected'; readonly model: string; readonly supportsLowReasoningEffort: boolean | undefined }
  | { readonly kind: 'skip'; readonly reason: string }

const NON_OPENAI_VENDORS = new Set(['anthropic', 'google', 'fireworks', 'moonshot ai', 'deepseek', 'xai'])
const OPENAI_NAME = /^(?:ft:)?(?:gpt|chatgpt|o\d+|codex|text-davinci|davinci)(?:[.:_\-]|$)/iu

export function copilotCatalogRows(raw: readonly unknown[]): CopilotCatalogRow[] {
  return raw.map(value => {
    const entry = record(value)
    const capabilities = record(entry.capabilities)
    const supports = record(capabilities.supports)
    return {
      id: typeof entry.id === 'string' ? entry.id : '',
      kind: typeof capabilities.type === 'string' ? capabilities.type : undefined,
      vendor: entry.vendor, family: capabilities.family,
      endpoints: Array.isArray(entry.supported_endpoints) ? entry.supported_endpoints : undefined,
      supportsResponses: supports.responses,
      reasoningEffort: supports.reasoning_effort,
      policy: record(entry.policy).state,
    }
  })
}

function record(value: unknown): Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value) ? value as Record<string, unknown> : {}
}

export function selectCopilotLiveModel(
  rows: readonly CopilotCatalogRow[], endpoint: CopilotEndpoint, settings: CopilotLiveSettings,
): Selection {
  const requested = configuredModel(endpoint, settings)
  const { model, nonOpenAi } = requested
  const matches = rows.filter(row => row.id === model && row.kind === 'chat')
  const row = matches[0]
  if (row === undefined) return { kind: 'skip', reason: `${model} is absent from the account’s chat catalog` }
  if (matches.length !== 1) throw new Error(`Copilot catalog contains multiple chat entries for ${model}`)
  if (nonOpenAi && !isNonOpenAi(row)) {
    throw new Error('COPILOT_CHAT_NON_OPENAI_MODEL requires a catalog-confirmed non-OpenAI model')
  }
  if (!declaresEndpoint(row, endpoint)) {
    return { kind: 'skip', reason: `${model} has no catalog declaration for ${copilotEndpointPath(endpoint)}` }
  }
  if (row.policy === 'disabled') {
    return { kind: 'skip', reason: `Copilot catalog policy disables ${model} for this account` }
  }
  return { kind: 'selected', model, supportsLowReasoningEffort: supportsLow(row.reasoningEffort) }
}

function configuredModel(endpoint: CopilotEndpoint, settings: CopilotLiveSettings) {
  if (endpoint === 'responses') return { model: decisionSampleModel(settings.COPILOT_RESPONSES_MODEL || undefined) }
  const nonOpenAi = settings.COPILOT_CHAT_NON_OPENAI_MODEL
  if (nonOpenAi !== undefined && nonOpenAi !== '') {
    if (settings.COPILOT_CHAT_MODEL) {
      throw new Error('Choose either COPILOT_CHAT_MODEL or COPILOT_CHAT_NON_OPENAI_MODEL')
    }
    if (OPENAI_NAME.test(nonOpenAi)) throw new Error('COPILOT_CHAT_NON_OPENAI_MODEL requires a non-OpenAI model')
    return { model: nonOpenAi, nonOpenAi: true }
  }
  return { model: decisionSampleModel(settings.COPILOT_CHAT_MODEL || undefined) }
}

function isNonOpenAi(row: CopilotCatalogRow): boolean {
  if (typeof row.vendor !== 'string') return false
  if (OPENAI_NAME.test(row.id) || (typeof row.family === 'string' && OPENAI_NAME.test(row.family))) return false
  const vendor = row.vendor.toLowerCase()
  if (NON_OPENAI_VENDORS.has(vendor)) return true
  return vendor === 'experimental' && /^kimi-k3-(?:base|copilot)$/u.test(row.id) && row.family === row.id
}

export function copilotEndpointPath(endpoint: CopilotEndpoint): string {
  return endpoint === 'responses' ? '/responses' : '/chat/completions'
}

function declaresEndpoint(row: CopilotCatalogRow, endpoint: CopilotEndpoint): boolean {
  if (row.endpoints !== undefined) return row.endpoints.includes(copilotEndpointPath(endpoint))
  return row.supportsResponses === (endpoint === 'responses')
}

function supportsLow(value: unknown): boolean | undefined {
  if (typeof value === 'boolean') return value
  return Array.isArray(value) ? value.includes('low') : undefined
}

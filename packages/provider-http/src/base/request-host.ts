import {
  type GenerateOptions, type ModelInvocationContext, type ResolvedModelInfo,
} from '@alvin0/ai-agent-sdk-core'
import { policy } from '../transport/policy.ts'
import type { HttpConnection, ProviderRequest } from './http-types.ts'

export type Generation = { connection: HttpConnection; model: ResolvedModelInfo }
type Modality = 'image' | 'document'
type Block = { type: string; content?: readonly Block[] }
type Fields = { maxTokens?: number; agentId?: boolean; providerOptionsBody?: boolean }
type Limits = { maxEvents: number; maxEventChars: number }

function has(block: Block, target: Modality): boolean {
  if (block.type === target) return true
  if (block.type !== 'tool-result' && block.type !== 'native-tool-call') return false
  return block.content!.some(child => has(child, target))
}

function present(options: GenerateOptions, model: ResolvedModelInfo, kind: Modality) {
  const found = options.messages.some(message => message.content.some(block => has(block as Block, kind)))
  if (!found) return null
  return model.inputModalities === undefined || model.inputModalities.includes(kind)
}

function tokenLimits(options: GenerateOptions, generation: Generation) {
  const request = options.maxTokens
  if (request != null) return [request]
  const model = generation.model.defaultMaxTokens
  if (model != null) return [undefined, model]
  return [undefined, undefined, generation.connection.defaultMaxTokens]
}

function bound(value?: number) {
  if (value == null) return undefined
  return Number.isFinite(value) ? value : false
}

function extraFields(context?: ModelInvocationContext) {
  const agentId = context?.agentId === undefined ? undefined : context.agentId
  const body = context?.providerOptions?.body === undefined ? undefined : context.providerOptions?.body
  return { agentId, body }
}

function available(options: GenerateOptions, generation: Generation, context?: ModelInvocationContext) {
  const { connection, model } = generation
  const image = present(options, model, 'image')
  const document = image === false ? null : present(options, model, 'document')
  if (image === false || document === false) {
    return { image, document, values: [], extra: {}, limits: {}, imageTool: false }
  }
  const values = tokenLimits(options, generation)
  const extra = extraFields(context)
  const imageTool = options.tools?.some(tool =>
    'type' in tool && tool.type === 'native' && tool.name === 'image-generation') ?? false
  const limits = { maxSseEvents: bound(connection.maxSseEvents), maxSseEventChars: bound(connection.maxSseEventChars) }
  return { image, document, values, extra, imageTool, limits }
}

/** The policy receives presence flags. Host-only field values never need to be serialized. */
export function captureRequest(
  adapter: { displayName: string }, generation: Generation, options: GenerateOptions, context?: ModelInvocationContext,
) {
  const { values, extra, ...observations } = available(options, generation, context)
  const { fields, limits } = policy<{ fields: Fields; limits: Limits }>('adapterRequest', {
    ...observations, tokens: values.map(value => value != null),
    agentId: 'agentId' in extra && extra.agentId !== undefined,
    body: 'body' in extra && extra.body !== undefined,
  }, { modalityNames: () => [adapter.displayName, options.model] })
  const request: ProviderRequest = {
    options, model: generation.model, connection: generation.connection,
    ...(fields.maxTokens === undefined ? {} : { maxTokens: values[fields.maxTokens]! }),
    ...(fields.agentId && 'agentId' in extra ? { agentId: extra.agentId! } : {}),
    ...(fields.providerOptionsBody && 'body' in extra ? { providerOptionsBody: extra.body! } : {}),
  }
  return { request, bounds: limits }
}

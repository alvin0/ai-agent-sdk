/**
 * Normalized request to Chat Completions wire JSON.
 *
 * Two things make this different from the Responses serializer. First, the wire
 * wants MESSAGES rather than a flat item list, so an assistant turn that spoke
 * and called two tools stays ONE message carrying both `content` and
 * `tool_calls`, while a tool result becomes its own `role: 'tool'` message
 * correlated by `tool_call_id`. Second, every optional field is gated by a
 * {@link ChatCompletionsDialect} flag, and a disabled flag means the key is
 * ABSENT — not `null`, not a default value. Some gateways reject an
 * unknown-but-null key outright, and a default silently changes behaviour
 * nobody asked for.
 *
 * @module ai-agent-sdk/protocols/openai-chat-completions/serialize
 */

import { MODEL_ERROR_CODES, ModelError, isNativeToolSchema } from '@alvin0/ai-agent-sdk-core'
import type {
  ModelOutputFormat,
  ModelToolSchema,
  ToolChoice,
  ToolSchema,
} from '@alvin0/ai-agent-sdk-core'
import type { ProtocolRequest } from './contract.ts'
import {
  currentTurnStart, replaysFrom, type ReplayContext,
} from './reasoning.ts'
import type {
  ChatCompletionsDialect,
  WireMessage,
  WireRequest,
  WireResponseFormat,
  WireTool,
  WireToolChoice,
} from './wire.ts'

import { appendMessage, joinedText } from './request-messages.ts'

/** The system prompt, plus any system-role messages, in order. */
function systemTextOf(request: ProtocolRequest): string {
  const fromMessages = request.options.messages
    .filter(message => message.role === 'system')
    .map(message => joinedText(message.content))
    .filter(text => text.length > 0)
  const all = request.options.system === undefined
    ? fromMessages
    : [request.options.system, ...fromMessages]
  return all.join('\n\n')
}

/** Map a tool schema; `strict` is left off because caller schemas are not vetted. */
function functionTool(tool: ToolSchema): WireTool {
  return {
    type: 'function',
    function: {
      name: tool.name,
      description: tool.description,
      parameters: { ...tool.parameters },
    },
  }
}

function toolOf(tool: ModelToolSchema): WireTool {
  if (!isNativeToolSchema(tool)) return functionTool(tool)
  // Chat Completions runs no tools of its own. Dropping the request silently
  // would hand back an answer produced without the search the caller required.
  throw new ModelError(
    `Chat Completions does not support the provider-native tool "${tool.name}"`,
    MODEL_ERROR_CODES.INVALID_REQUEST,
  )
}

function toolChoiceOf(choice: ToolChoice): WireToolChoice {
  if (typeof choice === 'string') return choice
  if (choice.type === 'native') {
    throw new ModelError(
      `Chat Completions cannot be forced to call the provider-native tool "${choice.name}"`,
      MODEL_ERROR_CODES.INVALID_REQUEST,
    )
  }
  return { type: 'function', function: { name: choice.name } }
}

/**
 * The reasoning-effort wire fields for one request, per `dialect.reasoningFormat`.
 *
 * The effort value itself is never translated — decision 1 sends whatever the
 * caller passed, verbatim, as a string. Only the FIELD(S) it travels on change
 * per format; see the `reasoningFormat` doc comment on {@link ChatCompletionsDialect}.
 */
function reasoningFieldsOf(
  format: ChatCompletionsDialect['reasoningFormat'],
  effort: string | undefined,
): Pick<WireRequest, 'reasoning_effort' | 'thinking'> {
  if (format === false || effort === undefined) return {}
  if (format === 'openai') return { reasoning_effort: effort }
  // 'deepseek': the endpoint reasons unless told not to, so `'off'` disables
  // thinking instead of merely omitting an effort the endpoint would ignore.
  if (effort === 'off') return { thinking: { type: 'disabled' } }
  return { thinking: { type: 'enabled' }, reasoning_effort: effort }
}

/**
 * Map the neutral output format onto `response_format`, per dialect state.
 *
 * A schema the endpoint cannot honour is an error rather than a downgrade to
 * free text: the caller is about to `JSON.parse` the answer.
 */
function responseFormatOf(
  format: ModelOutputFormat | undefined,
  structuredOutputs: ChatCompletionsDialect['structuredOutputs'],
): WireResponseFormat | undefined {
  if (format === undefined || structuredOutputs === false) {
    if (format !== undefined && format.type === 'json_schema' && structuredOutputs === false) {
      throw new ModelError(
        'This Chat Completions endpoint does not support structured output',
        MODEL_ERROR_CODES.INVALID_REQUEST,
      )
    }
    return undefined
  }
  if (format.type === 'text') return { type: 'text' }
  // `json-object`: JSON mode without a schema. The endpoint guarantees valid
  // JSON but not this shape, which is still strictly better than free text.
  if (structuredOutputs === 'json-object') return { type: 'json_object' }
  return {
    type: 'json_schema',
    json_schema: { name: format.name, schema: format.schema, strict: true },
  }
}

/**
 * Build the Chat Completions request body.
 * @param request - the resolved request, model, and output cap.
 * @param dialect - which optional fields this endpoint accepts.
 * @returns the wire body, ready to serialize.
 */
export function serializeChatCompletionsRequest(
  request: ProtocolRequest,
  dialect: ChatCompletionsDialect,
): WireRequest {
  const { options } = request
  const messages: WireMessage[] = []

  const system = systemTextOf(request)
  // The system prompt leads the array under whichever role this endpoint reads.
  if (system.length > 0) messages.push({ role: dialect.systemRole, content: system })

  const replay: ReplayContext | undefined = dialect.reasoningReplay === false
    ? undefined
    : { replay: dialect.reasoningReplay ?? 'auto', model: options.model }
  const turnStart = currentTurnStart(options.messages)
  options.messages.forEach((message, index) => {
    if (message.role === 'system') return // already folded in above
    // Only assistant messages of the tool loop in progress carry reasoning back.
    const replayHere = message.role === 'assistant' && index >= turnStart
      && replay !== undefined && replaysFrom(message, replay.replay) ? replay : undefined
    appendMessage(message, messages, replayHere)
  })

  const responseFormat = responseFormatOf(options.outputFormat, dialect.structuredOutputs)

  return {
    model: options.model,
    messages,
    stream: true,
    ...generationFields(request, dialect),
    ...requestToolFields(request, dialect),
    ...responseFormat === undefined ? {} : { response_format: responseFormat },
    ...dialect.promptCacheKey === undefined
      ? {}
      : { prompt_cache_key: dialect.promptCacheKey },
  }
}

function requestToolFields(request: ProtocolRequest, dialect: ChatCompletionsDialect) {
  const { options } = request
  const tools = dialect.tools && options.tools !== undefined && options.tools.length > 0
    ? options.tools.map(toolOf)
    : undefined
  return {
    ...tools === undefined ? {} : { tools },
    ...tools === undefined || options.toolChoice === undefined
      ? {}
      : { tool_choice: toolChoiceOf(options.toolChoice) },
    // Only meaningful alongside `tools`, and older gateways reject the key
    // outright, which is why the flag defaults off.
    ...tools !== undefined && dialect.parallelToolCalls ? { parallel_tool_calls: true } : {},
  }
}

function generationFields(request: ProtocolRequest, dialect: ChatCompletionsDialect) {
  const { options } = request
  return {
    ...dialect.streamUsage ? { stream_options: { include_usage: true } } : {},
    ...dialect.maxTokensField === false || request.maxTokens === undefined
      ? {}
      : { [dialect.maxTokensField]: request.maxTokens },
    ...samplingFields(request, dialect),
    // `frequency_penalty` and `presence_penalty` have no source in
    // `GenerateOptions`, so they are never sent. Same for `seed` and `user`:
    // `dialect.seed` exists so a provider that grows a source for it does not
    // have to re-thread the flag through the dialect first.
    ...dialect.stop && options.stop !== undefined && options.stop.length > 0
      ? { stop: [...options.stop] }
      : {},
    ...reasoningFieldsOf(dialect.reasoningFormat, options.reasoningEffort),
  }
}

function samplingFields(request: ProtocolRequest, dialect: ChatCompletionsDialect) {
  const { options } = request
  return {
    ...dialect.sampling && options.temperature !== undefined
      ? { temperature: options.temperature }
      : {},
    ...dialect.sampling && options.topP !== undefined ? { top_p: options.topP } : {},
  }
}

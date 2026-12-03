import { describe, expect, it } from 'vitest'
import { ToolCallId } from '@alvin0/ai-agent-sdk-core'
import { ReasoningEffortId } from '@alvin0/ai-agent-sdk-core'
import {
  createAssistantMessage,
  createTextMessage,
  createToolResultMessage,
} from '@alvin0/ai-agent-sdk-core'
import {
  serializeResponsesRequest,
  type ResponsesDialect,
} from '@alvin0/ai-agent-sdk-protocol-responses'
import { providerRequest } from './fixtures.ts'

const dialect: ResponsesDialect = {
  sampling: true,
  maxOutputTokens: true,
  structuredOutputs: true,
  store: false,
  include: ['reasoning.encrypted_content'],
}

describe('serializeResponsesRequest', () => {
  it('maps provider-neutral text and JSON Schema output formats', () => {
    const text = serializeResponsesRequest(providerRequest({
      messages: [createTextMessage('hi')], outputFormat: { type: 'text' },
    }), dialect)
    expect(text.text).toEqual({ format: { type: 'text' } })

    const schema = {
      type: 'object', properties: { answer: { type: 'string' } },
      required: ['answer'], additionalProperties: false,
    } as const
    const json = serializeResponsesRequest(providerRequest({
      messages: [createTextMessage('hi')],
      outputFormat: { type: 'json_schema', name: 'answer', schema },
    }), dialect)
    expect(json.text).toEqual({
      format: { type: 'json_schema', name: 'answer', schema, strict: true },
    })
    expect(() => serializeResponsesRequest(providerRequest({
      messages: [createTextMessage('hi')],
      outputFormat: { type: 'json_schema', name: 'answer', schema },
    }), { ...dialect, structuredOutputs: false })).toThrow(/does not support JSON Schema output/)
  })

  it('hoists the system prompt into instructions rather than a message item', () => {
    const body = serializeResponsesRequest(providerRequest({
      system: 'be terse',
      messages: [createTextMessage('hi')],
    }), dialect)
    expect(body.instructions).toBe('be terse')
    expect(body.input).toHaveLength(1)
  })

  it('sends an assistant turn as output_text, not input_text', () => {
    // Sending the model's own prior words as `input_text` would present them as
    // if the user had said them.
    const body = serializeResponsesRequest(providerRequest({
      messages: [
        createTextMessage('hi'),
        createAssistantMessage({
          content: [{ type: 'text', text: 'hello' }],
          source: { provider: 'p', model: 'm' },
        }),
      ],
    }), dialect)
    const assistant = body.input[1]
    expect(assistant?.type).toBe('message')
    if (assistant?.type !== 'message') return
    expect(assistant.content[0]).toEqual({ type: 'output_text', text: 'hello' })
  })

  it('replays Codex commentary phase only when the endpoint dialect accepts it', () => {
    const message = createAssistantMessage({
      content: [{ type: 'text', text: 'checking now', phase: 'commentary' }],
      source: { provider: 'codex', model: 'm' },
    })
    const codex = serializeResponsesRequest(providerRequest({ messages: [message] }), {
      ...dialect, messagePhase: true,
    })
    expect(codex.input[0]).toMatchObject({ type: 'message', phase: 'commentary' })

    const openai = serializeResponsesRequest(providerRequest({ messages: [message] }), dialect)
    expect(openai.input[0]).not.toHaveProperty('phase')
  })

  it('lifts a tool result to a top-level item instead of nesting it in a message', () => {
    const body = serializeResponsesRequest(providerRequest({
      messages: [createToolResultMessage({
        callId: ToolCallId('call_1'),
        content: [{ type: 'text', text: '22C' }],
        isError: false,
      })],
    }), dialect)
    expect(body.input).toEqual([
      { type: 'function_call_output', call_id: 'call_1', output: '22C' },
    ])
  })

  it('expands one assistant turn into ordered reasoning, text, and call items', () => {
    // The relative order is what the model reads back as its own prior turn, so
    // flattening must not reshuffle it.
    const body = serializeResponsesRequest(providerRequest({
      messages: [createAssistantMessage({
        content: [
          { type: 'reasoning', text: 'let me check', providerState: { id: 'rs_1', summary: ['let me check'] } },
          { type: 'text', text: 'checking now' },
          { type: 'tool-call', id: ToolCallId('call_a'), name: 'lookup', arguments: '{"q":"a"}' },
          { type: 'tool-call', id: ToolCallId('call_b'), name: 'lookup', arguments: '{"q":"b"}' },
        ],
        source: { provider: 'p', model: 'm' },
      })],
    }), dialect)
    expect(body.input.map(item => item.type)).toEqual([
      'reasoning',
      'message',
      'function_call',
      'function_call',
    ])
  })

  it('round-trips reasoning state so the model keeps its chain of thought', () => {
    const body = serializeResponsesRequest(providerRequest({
      messages: [createAssistantMessage({
        content: [{
          type: 'reasoning',
          text: 'summary text',
          providerState: { id: 'rs_9', encryptedContent: 'opaque', summary: ['summary text'] },
        }],
        source: { provider: 'p', model: 'm' },
      })],
    }), dialect)
    expect(body.input[0]).toEqual({
      type: 'reasoning',
      id: 'rs_9',
      summary: [{ type: 'summary_text', text: 'summary text' }],
      encrypted_content: 'opaque',
    })
  })

  it('reads fallback reasoning fields lazily and preserves their UTF-16 payload', () => {
    const reads: string[] = []
    const message = createAssistantMessage({ content: [], source: { provider: 'p', model: 'm' } })
    const block = {
      type: 'reasoning' as const,
      get providerState() { reads.push('providerState'); return { id: 'reason\ud800' } },
      get kind() { reads.push('kind'); return 'content' as const },
      get text() { reads.push('text'); return 'payload\ud800' },
    }
    const body = serializeResponsesRequest(providerRequest({
      messages: [{ ...message, content: [block] }],
    }), dialect)
    expect(reads).toEqual(['providerState', 'kind', 'text', 'text'])
    expect(body.input).toEqual([{
      type: 'reasoning', id: 'reason\ud800', summary: [], content: [{ type: 'reasoning_text', text: 'payload\ud800' }],
    }])
  })

  it('drops a reasoning item the provider never finished, which Responses cannot accept back', () => {
    const body = serializeResponsesRequest(providerRequest({
      messages: [createAssistantMessage({
        content: [
          { type: 'reasoning', text: 'half a thought' },
          { type: 'text', text: 'partial' },
        ],
        source: { provider: 'p', model: 'm' },
      })],
    }), dialect)
    expect(body.input.map(item => item.type)).toEqual(['message'])
  })

  it('encodes a base64 image as a data URL', () => {
    const body = serializeResponsesRequest(providerRequest({
      messages: [createTextMessage('look')],
    }), dialect)
    expect(body.input).toHaveLength(1)

    const withImage = serializeResponsesRequest(providerRequest({
      messages: [{
        ...createTextMessage('look'),
        content: [{ type: 'image', source: { kind: 'base64', mediaType: 'image/png', data: 'AAA' } }],
      }],
    }), dialect)
    const item = withImage.input[0]
    if (item?.type !== 'message') throw new Error('expected a message item')
    expect(item.content[0]).toEqual({
      type: 'input_image',
      image_url: 'data:image/png;base64,AAA',
    })
  })

  it('supports file-backed images and the original detail level', () => {
    const body = serializeResponsesRequest(providerRequest({
      messages: [{
        ...createTextMessage('inspect'),
        content: [{
          type: 'image',
          source: { kind: 'file', fileId: 'file_image_1' },
          detail: 'original',
        }],
      }],
    }), dialect)
    const item = body.input[0]
    if (item?.type !== 'message') throw new Error('expected a message item')
    expect(item.content[0]).toEqual({
      type: 'input_image', file_id: 'file_image_1', detail: 'original',
    })
  })

  it('encodes an inline PDF as an input_file data URL with a file name', () => {
    const body = serializeResponsesRequest(providerRequest({
      messages: [{
        ...createTextMessage('summarize'),
        content: [{
          type: 'document',
          source: { kind: 'base64', mediaType: 'application/pdf', data: 'JVBER' },
          filename: 'report-q3.pdf',
        }],
      }],
    }), dialect)
    const item = body.input[0]
    if (item?.type !== 'message') throw new Error('expected a message item')
    expect(item.content[0]).toEqual({
      type: 'input_file',
      filename: 'report-q3.pdf',
      file_data: 'data:application/pdf;base64,JVBER',
    })
  })

  it('defaults the document file name, because the API infers type from it', () => {
    const body = serializeResponsesRequest(providerRequest({
      messages: [{
        ...createTextMessage('summarize'),
        content: [{
          type: 'document',
          source: { kind: 'base64', mediaType: 'application/pdf', data: 'JVBER' },
        }],
      }],
    }), dialect)
    const item = body.input[0]
    if (item?.type !== 'message') throw new Error('expected a message item')
    expect(item.content[0]).toEqual({
      type: 'input_file', filename: 'document.pdf', file_data: 'data:application/pdf;base64,JVBER',
    })
  })

  it('maps file-backed and URL-backed documents onto their own wire fields', () => {
    const body = serializeResponsesRequest(providerRequest({
      messages: [{
        ...createTextMessage('compare'),
        content: [
          { type: 'document', source: { kind: 'file', fileId: 'file_doc_1' } },
          { type: 'document', source: { kind: 'url', url: 'https://example.com/a.pdf' } },
        ],
      }],
    }), dialect)
    const item = body.input[0]
    if (item?.type !== 'message') throw new Error('expected a message item')
    expect(item.content).toEqual([
      { type: 'input_file', file_id: 'file_doc_1' },
      { type: 'input_file', file_url: 'https://example.com/a.pdf' },
    ])
  })

  it('switches a tool result to structured parts when it carries a document', () => {
    const body = serializeResponsesRequest(providerRequest({
      messages: [createToolResultMessage({
        callId: ToolCallId('call_1'),
        content: [
          { type: 'text', text: 'here it is' },
          { type: 'document', source: { kind: 'file', fileId: 'file_doc_1' } },
        ],
        isError: false,
      })],
    }), dialect)
    const item = body.input[0]
    if (item?.type !== 'function_call_output') throw new Error('expected a function_call_output item')
    expect(item.output).toEqual([
      { type: 'input_text', text: 'here it is' },
      { type: 'input_file', file_id: 'file_doc_1' },
    ])
  })

  it('maps reasoning effort and provider-native tools', () => {
    const body = serializeResponsesRequest(providerRequest({
      messages: [createTextMessage('find and illustrate the latest result')],
      reasoningEffort: ReasoningEffortId('medium'),
      tools: [
        {
          type: 'native', name: 'web-search', searchContextSize: 'high',
          allowedDomains: ['example.com'],
          userLocation: { country: 'VN', timezone: 'Asia/Bangkok' },
        },
        {
          type: 'native', name: 'image-generation', format: 'webp',
          quality: 'high', partialImages: 2,
        },
      ],
    }), dialect)
    expect(body.reasoning).toMatchObject({ effort: 'medium' })
    expect(body.tools).toEqual([
      {
        type: 'web_search', search_context_size: 'high',
        filters: { allowed_domains: ['example.com'] },
        user_location: { type: 'approximate', country: 'VN', timezone: 'Asia/Bangkok' },
      },
      {
        type: 'image_generation', output_format: 'webp', quality: 'high', partial_images: 2,
      },
    ])
  })

  it('replays native tool state in later stateless requests', () => {
    const body = serializeResponsesRequest(providerRequest({
      messages: [createAssistantMessage({
        content: [{
          type: 'native-tool-call', id: 'ws_1', name: 'web-search', content: [],
          providerState: {
            type: 'web_search_call', id: 'ws_1', status: 'completed',
            action: { type: 'search', query: 'SDK' },
          },
        }],
        source: { provider: 'openai', model: 'm' },
      })],
    }), dialect)
    expect(body.input).toEqual([{
      type: 'web_search_call', id: 'ws_1', status: 'completed',
      action: { type: 'search', query: 'SDK' },
    }])
  })

  it('asks web search for images only when told to', () => {
    const body = serializeResponsesRequest(providerRequest({
      messages: [createTextMessage('find a photo')],
      tools: [{ type: 'native', name: 'web-search', searchContentTypes: ['text', 'image'] }],
    }), dialect)
    expect(body.tools).toEqual([{ type: 'web_search', search_content_types: ['text', 'image'] }])
  })

  it('replays a generated image from its content, and from a legacy item that still holds it', () => {
    const replay = (block: object) => serializeResponsesRequest(providerRequest({
      messages: [createAssistantMessage({ content: [block as never], source: { provider: 'openai', model: 'm' } })],
    }), dialect).input
    expect(replay({
      type: 'native-tool-call', id: 'ig_1', name: 'image-generation', status: 'completed',
      content: [{ type: 'image', source: { kind: 'base64', mediaType: 'image/png', data: 'IMG' } }],
      providerState: { type: 'image_generation_call', id: 'ig_1', status: 'completed' },
    })).toEqual([{ type: 'image_generation_call', id: 'ig_1', status: 'completed', result: 'IMG' }])
    expect(replay({
      type: 'native-tool-call', id: 'ig_1', name: 'image-generation', content: [],
      providerState: { type: 'image_generation_call', id: 'ig_1', status: 'completed', result: 'OLD' },
    })).toEqual([{ type: 'image_generation_call', id: 'ig_1', status: 'completed', result: 'OLD' }])
  })

  it('replaces empty tool arguments with valid JSON', () => {
    const body = serializeResponsesRequest(providerRequest({
      messages: [createAssistantMessage({
        content: [{ type: 'tool-call', id: ToolCallId('c'), name: 'noop', arguments: '' }],
        source: { provider: 'p', model: 'm' },
      })],
    }), dialect)
    const item = body.input[0]
    if (item?.type !== 'function_call') throw new Error('expected a function_call item')
    expect(item.arguments).toBe('{}')
  })

  it('omits sampling and output cap for a dialect that has no such fields', () => {
    const codexLike: ResponsesDialect = { ...dialect, sampling: false, maxOutputTokens: false }
    const body = serializeResponsesRequest(providerRequest({
      messages: [createTextMessage('hi')],
      temperature: 0.5,
      topP: 0.9,
    }), codexLike)
    expect(body.temperature).toBeUndefined()
    expect(body.top_p).toBeUndefined()
    expect(body.max_output_tokens).toBeUndefined()
  })

  it('sends sampling and output cap for a dialect that accepts them', () => {
    const body = serializeResponsesRequest(providerRequest({
      messages: [createTextMessage('hi')],
      temperature: 0.5,
    }, 1_234), dialect)
    expect(body.temperature).toBe(0.5)
    expect(body.max_output_tokens).toBe(1_234)
  })

  it('sends `store` when the dialect has a value for it', () => {
    const body = serializeResponsesRequest(providerRequest({
      messages: [createTextMessage('hi')],
    }), { ...dialect, store: true })
    expect(body.store).toBe(true)
  })

  it('omits `store` entirely for an endpoint that rejects the field', () => {
    const { store: _store, ...rest } = dialect
    const body = serializeResponsesRequest(providerRequest({
      messages: [createTextMessage('hi')],
    }), rest)
    expect('store' in body).toBe(false)
  })

  it('omits `include` entirely for an endpoint that rejects the field', () => {
    const body = serializeResponsesRequest(providerRequest({
      messages: [createTextMessage('hi')],
    }), { ...dialect, include: [] })
    expect('include' in body).toBe(false)
  })

  it('maps the neutral tool-choice vocabulary', () => {
    const named = serializeResponsesRequest(providerRequest({
      messages: [createTextMessage('hi')],
      tools: [{ name: 't', description: 'd', parameters: { type: 'object' } }],
      toolChoice: { type: 'tool', name: 't' },
    }), dialect)
    expect(named.tool_choice).toEqual({ type: 'function', name: 't' })
    expect(named.tools?.[0]).toEqual({
      type: 'function',
      name: 't',
      description: 'd',
      strict: false,
      parameters: { type: 'object' },
    })
  })
})

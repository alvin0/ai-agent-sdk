const argumentsJson = '{"city":"Hanoi"}'
const identity = { provider: 'offline', model: 'gpt-6-luna' }
const userSource = { kind: 'user' }
const previousTool = { type: 'tool-call', id: 'prior', name: 'lookup', arguments: argumentsJson }
const previousResult = { type: 'tool-result', toolCallId: 'prior', content: [{ type: 'text', text: 'Found it.' }] }
const tools = [{
  name: 'lookup', description: 'Find a city.', parameters: { type: 'object', properties: { city: { type: 'string' } } },
}]

export const request = {
  options: {
    ...identity, system: 'Use the supplied tools when needed.',
    messages: [
      { id: 'question', role: 'user', source: userSource, content: [{ type: 'text', text: 'Find Hanoi.' }] },
      { id: 'call', role: 'assistant', source: { kind: 'model', ...identity },
        content: [{ type: 'text', text: 'Checking.' }, previousTool] },
      { id: 'result', role: 'user', source: { kind: 'tool', callId: 'prior' }, content: [previousResult] },
      { id: 'follow-up', role: 'user', source: userSource, content: [{ type: 'text', text: 'Check again.' }] },
    ],
    tools,
  },
  maxTokens: 100,
}

const reasoning = 'Check the record.'
const text = 'Looking up Hanoi.'
const responseUsage = { input_tokens: 10, output_tokens: 3, total_tokens: 13 }
const responseReasoning = { id: 'thought', type: 'reasoning', summary: [{ type: 'summary_text', text: reasoning }] }
const responseMessage = { id: 'text', type: 'message', content: [{ type: 'output_text', text }] }
const responseTool = { id: 'tool', type: 'function_call', call_id: 'call', name: 'lookup', arguments: argumentsJson }
const responses = [
  { type: 'response.output_item.added', item: { id: 'thought', type: 'reasoning' } },
  { type: 'response.reasoning_summary_text.delta', item_id: 'thought', summary_index: 0, delta: reasoning },
  { type: 'response.output_item.done', item: responseReasoning },
  { type: 'response.output_item.added', item: { id: 'text', type: 'message' } },
  { type: 'response.output_text.delta', item_id: 'text', delta: text },
  { type: 'response.output_item.done', item: responseMessage },
  { type: 'response.output_item.added', item: { ...responseTool, arguments: '' } },
  { type: 'response.function_call_arguments.delta', item_id: 'tool', delta: '{"city":' },
  { type: 'response.function_call_arguments.delta', item_id: 'tool', delta: '"Hanoi"}' },
  { type: 'response.output_item.done', item: responseTool },
  { type: 'response.completed', response: { usage: responseUsage } },
]

const anthropic = [
  { type: 'message_start', message: { usage: { input_tokens: 10 } } },
  { type: 'content_block_start', index: 0, content_block: { type: 'thinking', thinking: '' } },
  { type: 'content_block_delta', index: 0, delta: { type: 'thinking_delta', thinking: reasoning } },
  { type: 'content_block_stop', index: 0 },
  { type: 'content_block_start', index: 1, content_block: { type: 'text', text: '' } },
  { type: 'content_block_delta', index: 1, delta: { type: 'text_delta', text } },
  { type: 'content_block_stop', index: 1 },
  { type: 'content_block_start', index: 2, content_block: { type: 'tool_use', id: 'call', name: 'lookup', input: {} } },
  { type: 'content_block_delta', index: 2, delta: { type: 'input_json_delta', partial_json: '{"city":' } },
  { type: 'content_block_delta', index: 2, delta: { type: 'input_json_delta', partial_json: '"Hanoi"}' } },
  { type: 'content_block_stop', index: 2 },
  { type: 'message_delta', delta: { stop_reason: 'tool_use' }, usage: { output_tokens: 3 } },
  { type: 'message_stop' },
]

const chat = [
  { choices: [{ index: 0, delta: { reasoning_content: reasoning } }] },
  { choices: [{ index: 0, delta: { content: text } }] },
  { choices: [{ index: 0, delta: { tool_calls: [{
    index: 0, id: 'call', type: 'function', function: { name: 'lookup', arguments: '{"city":' },
  }] } }] },
  { choices: [{ index: 0, delta: { tool_calls: [{ index: 0, function: { arguments: '"Hanoi"}' } }] } }] },
  { choices: [{ index: 0, delta: {}, finish_reason: 'tool_calls' }] },
  { choices: [], usage: { prompt_tokens: 10, completion_tokens: 3, total_tokens: 13 } },
  '[DONE]',
]

const gemini = [
  { event_type: 'step.start', index: 0, step: { type: 'thought' } },
  { event_type: 'step.delta', index: 0, delta: { type: 'thought_signature', signature: 'sig' } },
  { event_type: 'step.delta', index: 0, delta: {
    type: 'thought_summary', content: { type: 'text', text: reasoning },
  } },
  { event_type: 'step.stop', index: 0 },
  { event_type: 'step.start', index: 1, step: { type: 'model_output' } },
  { event_type: 'step.delta', index: 1, delta: { type: 'text', text } },
  { event_type: 'step.stop', index: 1 },
  { event_type: 'step.start', index: 2, step: {
    type: 'function_call', id: 'call', name: 'lookup', arguments: {},
  } },
  { event_type: 'step.delta', index: 2, delta: { type: 'arguments_delta', arguments: '{"city":' } },
  { event_type: 'step.delta', index: 2, delta: { type: 'arguments_delta', arguments: '"Hanoi"}' } },
  { event_type: 'step.stop', index: 2 },
  { event_type: 'interaction.completed', interaction: {
    status: 'requires_action', usage: { total_input_tokens: 10, total_output_tokens: 3, total_tokens: 13 },
  } },
]

function workload(key, exportName, probe, frames) {
  return {
    path: `protocol-${key}`,
    exportName,
    probe,
    frames: frames.map(frame => typeof frame === 'string'
      ? { data: frame, event: undefined }
      : { data: JSON.stringify(frame), event: frame.event_type }),
  }
}

export const workloads = [
  workload('responses', 'openAiResponsesProtocol', ['ResponsesStream', 'open'], responses),
  workload('anthropic-messages', 'anthropicMessagesProtocol', ['AnthropicStream', 'opened'], anthropic),
  workload('openai-chat-completions', 'openAiChatCompletionsProtocol', ['ChatStreamPolicy', 'followChoice'], chat),
  workload('gemini-interactions', 'geminiInteractionsProtocol', ['GeminiStream', 'nextIndex'], gemini),
]

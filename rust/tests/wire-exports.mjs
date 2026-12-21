export const wireExports = {
  responses: ['ResponsesTranslator', 'responsesSerialize', 'responsesMetadata'],
  'openai-chat-completions': [
    'ChatTranslator', 'chatSerialize', 'chatProject', 'chatSlots', 'ChatSlotPlan', 'chatOperation',
  ],
  'anthropic-messages': [
    'AnthropicTranslator', 'anthropicSerialize', 'anthropicMetadata', 'anthropicHeaders',
  ],
  'gemini-interactions': [
    'GeminiTranslator', 'geminiSerialize', 'geminiMetadata',
  ],
}

export const nativeWireExports = new Set(Object.values(wireExports).flat())

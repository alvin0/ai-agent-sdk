export const wireExports = {
  responses: [
    'ResponsesStream', 'responsesOutputFormat', 'responsesReplayContent', 'responsesReplaySummary',
    'responsesUncachedInput', 'responsesRequestPlan',
  ],
  'openai-chat-completions': [
    'ChatStreamPolicy', 'chatMessagePlan', 'chatThinkPlan', 'chatToolOrder',
  ],
  'anthropic-messages': [
    'AnthropicStream', 'AnthropicRequest', 'anthropicThinkingBudget',
  ],
  'gemini-interactions': [
    'GeminiStream', 'geminiStepKind', 'geminiDeltaAction', 'geminiReplayAction', 'geminiRequestPlan',
  ],
}

export const nativeWireExports = new Set([...Object.values(wireExports).flat(), 'chatThinkPlanText'])

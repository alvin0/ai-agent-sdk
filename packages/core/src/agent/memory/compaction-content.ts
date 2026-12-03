import type { ContentBlock, ToolResultBlock } from '../../message/index.ts'
import { createMessage, type Message } from '../../message/index.ts'
import { boundedText, boundedToolArguments, createReplayWindows, type ReplayRewrite } from './summary-replay-windows.ts'

export interface CharacterBudget { remaining: number }

export const COMPACTION_INSTRUCTION = [
  'You are performing a CONTEXT CHECKPOINT COMPACTION for a long-running AI agent task.',
  'Condense the conversation above into a handoff that lets another model continue without '
    + 'forgetting the original purpose.',
  '',
  'Output exactly these Markdown sections, in order, using terse bullets. Write "(none)" for an empty section.',
  '## Primary Request and Intent',
  '## Progress and Completed Work',
  '## Decisions and Rationale',
  '## Constraints and User Preferences',
  '## Important Files, Symbols, and Evidence',
  '## Errors and Failed Approaches',
  '## Pending Work',
  '## Current Work',
  '## Next Step',
  '## Critical Context',
  '',
  'Preserve exact paths, identifiers, commands, error strings, numeric limits, and user corrections when they matter.',
  'Under Important Files, mark relevant files as inspected or modified and preserve the exact '
    + 'declarations or findings needed next.',
  'Under Current Work, record the last successful tool action, the latest verification result, and '
    + 'whether any edit is still partial.',
  'Under Next Step, name one direct edit or command. Do not recommend rereading an unchanged file '
    + 'whose relevant contents are already recorded.',
  'Do not reveal hidden chain-of-thought. Record only public progress, observed evidence, '
    + 'decisions, and actionable context.',
  'If an earlier <compacted-summary> exists, merge still-valid facts with newer information and drop stale facts.',
  'Output only the checkpoint. Do not call tools and do not acknowledge the compaction.',
].join('\n')

export function sanitizeForSummary(
  message: Message,
  maxChars: number,
  budget: CharacterBudget,
): Message {
  const replay = createReplayWindows(message, maxChars, budget)
  const rewrite: ReplayRewrite = replay ?? {
    text: value => ({ type: 'text', text: boundedText(value, maxChars, budget) }),
    toolCall: leaf => {
      leaf.arguments = boundedToolArguments(leaf.arguments, maxChars, budget)
      return leaf
    },
  }
  const content = message.content.flatMap(block => sanitizeBlock(block, rewrite))
  replay?.finish()
  const source = message.source.kind === 'model'
    ? { kind: 'model' as const, provider: message.source.provider, model: message.source.model }
    : message.source
  return createMessage({ role: message.role, source, content })
}

function sanitizeBlock(
  block: ContentBlock,
  rewrite: ReplayRewrite,
): ContentBlock[] {
  switch (block.type) {
    case 'text': return [rewrite.text(block.text)]
    case 'reasoning': return block.text.length === 0 ? [] : [
      rewrite.text(`[Reasoning summary] ${block.text}`),
    ]
    case 'image': return [rewrite.text(`[Image input: ${block.source.kind}]`)]
    case 'document': return [rewrite.text(`[Document input: ${documentLabel(block)}]`)]
    case 'tool-call': return [rewrite.toolCall({ ...block, arguments: block.arguments })]
    case 'tool-result': return [{
      ...block,
      content: block.content.flatMap(child => sanitizeBlock(child, rewrite)),
    } satisfies ToolResultBlock]
    case 'native-tool-call': return [rewrite.text(
        `[Native tool ${block.name} (${nativeStatus(block)})] ${safeJson(nativeArguments(block))}`,
      )]
    default: return [rewrite.text(`[Unsupported content block: ${safeJson(block)}]`)]
  }
}

function safeJson(value: unknown): string {
  try { return JSON.stringify(value) ?? '' } catch { return String(value) }
}
function documentLabel(block: Extract<ContentBlock, { type: 'document' }>): string {
  return block.filename ?? block.source.kind
}
function nativeStatus(block: Extract<ContentBlock, { type: 'native-tool-call' }>): string {
  return block.status ?? 'unknown'
}
function nativeArguments(block: Extract<ContentBlock, { type: 'native-tool-call' }>): unknown {
  return block.arguments ?? {}
}

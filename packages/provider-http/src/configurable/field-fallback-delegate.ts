import type { StreamChunk } from '@alvin0/ai-agent-sdk-core'

// Delegate in the JavaScript engine so individual yields stay within the source iterator.
export async function* delegate(
  select: () => { stream: AsyncIterable<StreamChunk> } | { pending: Promise<{ stream: AsyncIterable<StreamChunk> }> },
  recover: (error: unknown) => Promise<{ stream: AsyncIterable<StreamChunk> }>,
): AsyncGenerator<StreamChunk> {
  try {
    const chosen = select()
    yield* ('pending' in chosen ? (await chosen.pending).stream : chosen.stream)
  } catch (error) {
    yield* (await recover(error)).stream
  }
}

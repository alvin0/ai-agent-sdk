/** Decode provider SSE bytes through the portable Rust parser. */

import { DEFAULT_SSE_TEARDOWN_TIMEOUT_MS } from './config.ts'
import { parseSseBounded } from './parser.ts'

/** One decoded server-sent event. */
export interface SseEvent {
  /**
   * The event name, or `undefined` when the server declared none.
   *
   * NOT defaulted to `'message'` the way a browser `EventSource` would. Absence is
   * reported faithfully, which is what lets an adapter tell Anthropic's named
   * events apart from OpenAI's anonymous data-only frames.
   */
  event: string | undefined
  /** The event's data payload. */
  data: string
}

/**
 * Parse an SSE byte stream into events, in arrival order.
 *
 * Framing is spec-strict: an event dispatches only on its blank-line terminator,
 * so an unterminated tail at EOF is truncation rather than a flushable payload.
 * @param stream - raw SSE bytes, as `Response.body` provides them. Reads may split
 *   anywhere, including mid-codepoint; the streaming decoder handles that.
 * @param onActivity - called on every frame INCLUDING comments. Providers send
 *   comment-only keepalives during long pauses, so a liveness watchdog has to
 *   count them as activity even though they carry no data.
 * @returns each event in arrival order; returns normally at end of body.
 */
export function parseSse(
  stream: ReadableStream<Uint8Array>,
  onActivity?: () => void,
  teardownTimeoutMs = DEFAULT_SSE_TEARDOWN_TIMEOUT_MS,
): AsyncGenerator<SseEvent> {
  return parseSseBounded(stream, onActivity, teardownTimeoutMs)
}

import type { SpanId, TraceId } from "../../observation/context.ts"
import { randomDraw } from "./platform-effects.ts"

// Every identity obtains exactly its own bytes and keeps one buffer for its
// retries. No entropy is retained across calls or shared between runtimes.
type ModelIds = { modelCallId: TraceId; spanId: SpanId }
type TurnIds = { runId: TraceId; traceId: TraceId; firstModel: ModelIds }

const draw = (bytes: number, layout: Parameters<typeof randomDraw>[1]) => randomDraw(bytes, layout,
  new Uint8Array(bytes))
export const modelIdentity = () => JSON.parse(draw(24, "model")) as ModelIds
export const turnIdentity = () => JSON.parse(draw(64, "turn")) as TurnIds & { spanId: SpanId }
export const memberIdentity = () => JSON.parse(draw(80, "member")) as TurnIds & { reportTraceId: TraceId;
  parentSpanId: SpanId }
export const runTraceId = () => draw(16, "hex") as TraceId
export const runSpanId = () => draw(8, "hex") as SpanId

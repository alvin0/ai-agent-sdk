import type { EmbeddingBatchRequest } from '../../embedding/request.ts'
export function captureRequestIndexes(request: EmbeddingBatchRequest): number[] {
  return request.items.map(item => item.index)
}

type Context = import('../../observation/report.ts').ModelInvocationContext
type Start = NonNullable<Context['startProviderAttempt']>
type Attempt = import('../../observation/report.ts').ProviderAttemptHandle

/** The start callback is unbound. Call end on its original handle. */
export function observeEmbeddingContext(context: Context, start: Start, track: (value: unknown) => void): Context {
  return {
    ...context,
    async startProviderAttempt(...args): Promise<Attempt> {
      const handle = await start(...args)
      return {
        attemptId: handle.attemptId,
        attemptNumber: handle.attemptNumber,
        traceparent: handle.traceparent,
        end(input) {
          track(input.dispatchState)
          return handle.end(input)
        },
      }
    },
  }
}

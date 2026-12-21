import type { ToolReply } from "./run-engine-tools.ts"
type Completion = { reply: ToolReply } | { thrown: unknown }

// Observe async settlement even after the teardown deadline. A synchronous
// callback needs no promise adapter, extra timer or abort listener.
export function invokeSingleTool(body: () => ToolReply | Promise<ToolReply>, signal: AbortSignal, teardown: number):
  Completion | Promise<Completion | undefined> {
  try {
    const result = body()
    if (!(result instanceof Promise)) return { reply: result }
    return new Promise(resolve => {
      let timer: ReturnType<typeof setTimeout> | undefined
      const cancel = () => { timer = setTimeout(() => resolve(undefined), teardown) }
      const settle = (value: Completion) => {
        signal.removeEventListener('abort', cancel)
        clearTimeout(timer)
        resolve(value)
      }
      if (signal.aborted) cancel()
      else signal.addEventListener('abort', cancel, { once: true })
      void result.then(reply => settle({ reply }), thrown => settle({ thrown }))
    })
  } catch (thrown) { return { thrown } }
}

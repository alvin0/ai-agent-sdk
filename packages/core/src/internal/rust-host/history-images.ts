import { agentPolicy, requireAgentRuntime } from './agent-policy.ts'
import { serializedBytes } from '../../agent/history/config.ts'
import { imageProjectionCaches } from '../../agent/history/image-retention.ts'
type Binding = <T>(name: string, ...args: unknown[]) => T
let binding: Binding | undefined
// Keep the native iterator protocol, including IteratorClose on a throwing
// visitor, inside a single host call. Rust supplies each child's weight.
function sum(this: { visit(child: unknown, api: unknown): number }, items: Iterable<unknown>) {
  let total = 0
  for (const child of items) total += this.visit(child, this)
  return total
}

function createHost() {
  return { sum, agentPolicy, serializedBytes, freezeWithContent, freezeEvent, caches: imageProjectionCaches }
}
let host: ReturnType<typeof createHost> | undefined
export function historyImageEffects() {
  host ??= createHost()
  binding ??= requireAgentRuntime().coreJsGlue('historyImagesFactory', [host]) as Binding
  return host
}
export const historyImages: Binding = (name, ...args) => {
  if (!binding) historyImageEffects()
  return binding!(name, ...args)
}
function freezeWithContent(source: object, content: readonly unknown[], cloneContent: boolean): object {
  return Object.freeze({ ...source, content: cloneContent ? [...content] : content })
}

function freezeEvent(source: object, message: object) {
  return Object.freeze({ ...source, message })
}

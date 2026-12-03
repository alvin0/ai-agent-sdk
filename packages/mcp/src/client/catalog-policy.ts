import type { ToolFilter } from '@alvin0/ai-agent-sdk-core/tools'
import { getMcpRuntime } from '../internal/rust-runtime/index.ts'
import { filterRemoteTools } from './runtime-helpers.ts'

const NO_ALLOWLIST = 0xFFFF_FFFF

export function selectRemoteTools<T extends { readonly name: string }>(
  tools: readonly T[], filter: ToolFilter | undefined,
): readonly T[] {
  const plan = getMcpRuntime()?.mcpCatalogPlan
  if (plan === undefined) return filterRemoteTools(tools, filter)
  return Array.from(plan(catalogWords(tools, filter?.allow, filter?.deny ?? [])), index => tools[index]!)
}

function catalogWords(
  tools: readonly { readonly name: string }[], allow: readonly string[] | undefined, deny: readonly string[],
): Uint32Array {
  const words = new Uint32Array(2 + (allow?.length ?? 0) + deny.length + tools.length)
  words[0] = allow?.length ?? NO_ALLOWLIST
  words[1] = deny.length
  // The protocol client has already decoded the catalog into objects. Intern
  // their names in JavaScript so the batch preserves exact UTF-16 equality.
  const names = new Map<string, number>()
  let offset = 2
  const append = (name: string): void => {
    const existing = names.get(name)
    const token = existing ?? names.size + 1
    if (existing === undefined) names.set(name, token)
    words[offset++] = token
  }
  if (allow !== undefined) for (const name of allow) append(name)
  for (const name of deny) append(name)
  for (const tool of tools) append(tool.name)
  return words
}

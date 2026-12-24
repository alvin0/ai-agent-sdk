import { syncAgentPolicy, type AgentEffect } from '../../internal/rust-host/agent-policy.ts'
import { requireTeamRuntime } from './team-runtime.ts'

const owners = new WeakMap<object, ReturnType<typeof createSurface>>()

export function teamSurface(owner?: object) {
  if (owner === undefined) return createSurface()
  const existing = owners.get(owner)
  if (existing !== undefined) return existing
  const surface = createSurface()
  owners.set(owner, surface)
  return surface
}

function createSurface() {
  const Binding = requireTeamRuntime().TeamSurface
  if (typeof Binding !== 'function') throw new Error(
    'The @alvin0/ai-agent-sdk-core package requires the Rust team runtime')
  const handle = new Binding()
  return <T>(operation: string, input: unknown = null, effect?: AgentEffect): T =>
    syncAgentPolicy((name, json, callback) => handle.dispatch(name, json, callback), operation, input, effect)
}

let policy: ReturnType<typeof teamSurface> | undefined
export const teamSurfacePolicy: ReturnType<typeof teamSurface> = (operation, input, effect) =>
  (policy ??= teamSurface())(operation, input, effect)

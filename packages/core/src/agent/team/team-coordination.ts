import { AgentSdkError } from '../../errors/index.ts'
import { getPersistentRustRuntime, type WaitGraph } from '../../internal/rust-runtime/index.ts'
import { releaseOnce } from '../../primitives/release.ts'
import { utf16Units } from '../../primitives/utf16.ts'

interface TeamWaitGraph {
  wouldCycle(sender: string, target: string): boolean
  hold(sender: string, target: string): void
  release(sender: string, target: string): void
  clear(): void
}

export class TeamCoordination {
  private readonly graph: TeamWaitGraph

  constructor() {
    const Graph = getPersistentRustRuntime()?.WaitGraph
    this.graph = Graph === undefined ? new CompatibilityWaitGraph() : new RustWaitGraph(new Graph())
  }

  beginWait(requireAddress: (name: string) => unknown, sender: string, targets: readonly string[]): () => void {
    for (const target of targets) {
      requireAddress(target)
      if (this.graph.wouldCycle(sender, target)) {
        throw new AgentSdkError('wait_agents would create a coordination cycle', 'TEAM_WAIT_CYCLE')
      }
    }
    for (const target of targets) this.graph.hold(sender, target)
    return releaseOnce(() => {
      for (const target of targets) this.graph.release(sender, target)
    })
  }

  clear(): void { this.graph.clear() }
}

class RustWaitGraph implements TeamWaitGraph {
  constructor(private readonly binding: WaitGraph) {}

  wouldCycle(sender: string, target: string): boolean {
    return typeof sender === 'string' && this.binding.wouldCycle(utf16Units(sender), utf16Units(target))
  }

  hold(sender: string, target: string): void {
    if (typeof sender === 'string' && typeof target === 'string') {
      this.binding.hold(utf16Units(sender), utf16Units(target))
    }
  }

  release(sender: string, target: string): void {
    if (typeof sender === 'string' && typeof target === 'string') {
      this.binding.release(utf16Units(sender), utf16Units(target))
    }
  }

  clear(): void { this.binding.clear() }
}

class CompatibilityWaitGraph implements TeamWaitGraph {
  private readonly edges = new Map<string, Map<string, number>>()

  wouldCycle(sender: string, target: string): boolean {
    return hasWaitPath(this.edges, target, sender, new Set())
  }

  hold(sender: string, target: string): void {
    const outgoing = this.edges.get(sender) ?? new Map<string, number>()
    this.edges.set(sender, outgoing)
    outgoing.set(target, (outgoing.get(target) ?? 0) + 1)
  }

  release(sender: string, target: string): void {
    const outgoing = this.edges.get(sender)
    if (outgoing === undefined) return
    const count = outgoing.get(target) ?? 0
    if (count <= 1) outgoing.delete(target)
    else outgoing.set(target, count - 1)
    if (outgoing.size === 0) this.edges.delete(sender)
  }

  clear(): void { this.edges.clear() }
}

function hasWaitPath(
  edges: Map<string, Map<string, number>>, from: string, target: string, visited: Set<string>,
): boolean {
  if (from === target) return true
  if (visited.has(from)) return false
  visited.add(from)
  for (const next of edges.get(from)?.keys() ?? []) {
    if (hasWaitPath(edges, next, target, visited)) return true
  }
  return false
}

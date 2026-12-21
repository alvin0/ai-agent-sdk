import { AgentSdkError } from '../../errors/index.ts'
import { runRustPolicy } from '../../internal/rust-host/policy.ts'
import { requireRustRuntime } from '../../internal/rust-runtime/index.ts'
import { requireTeamRuntime } from './team-runtime.ts'

export class TeamCoordination {
  private readonly graph = new (requireTeamRuntime().WaitGraph)()

  beginWait(requireAddress: (name: string) => unknown, sender: string, targets: readonly string[]): () => void {
    return requireRustRuntime().coreJsGlue('c1cPolicy', [
      'teamWait', this.graph, requireAddress, sender, targets, { runRustPolicy, AgentSdkError },
    ]) as () => void
  }

  clear(): void { this.graph.clear() }
}

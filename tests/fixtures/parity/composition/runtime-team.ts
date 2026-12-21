import { ModelAdapter } from '../../../../packages/core/src/contract/adapter.ts'
import { createRuntimeCompositionOwner } from '../../../../packages/core/src/composition/runtime/owner.ts'
import type { LinkedAgentSendInput } from '../../../../packages/core/src/agent/team/types.ts'

export async function runtimeTeamScenario(): Promise<Record<string, unknown>> {
  class FixtureAdapter extends ModelAdapter {
    async *stream() { yield { type: 'finish', reason: { kind: 'stop' } } as const }
  }
  const runtime = await createRuntimeCompositionOwner({
    providers: [{
      kind: 'model-provider-plugin', apiVersion: 1, id: 'team-provider', family: 'team-family',
      displayName: 'Team fixture', routes: ['team'], defaultModel: { provider: 'team', id: 'fixture' },
      setup(registrar) { registrar.registerAdapter(['team'], new FixtureAdapter()) },
    }],
  })
  const agent = runtime.agent({ id: 'parity-agent', model: { provider: 'team', id: 'fixture' },
    instructions: 'Fixture.', compaction: false })
  const events: string[] = []
  const team = runtime.team({ id: 'parity-team', members: [{ name: 'lead', agent }],
    onEvent(event) { events.push(event.type) },
  })
  const transport = {
    protocol: 'parity-link', agentId: 'remote', label: 'before',
    async send(input: LinkedAgentSendInput) {
      return { kind: 'message' as const, succeeded: true, text: this.label + ':' + input.sender,
        contextId: input.logger === undefined ? 'no-logger' : 'logger' }
    },
  }
  const unlink = team.linkAgent({ name: 'remote', transport })
  transport.label = 'after'
  const send = transport.send
  transport.send = async () => { throw new Error('replaced') }
  const message = await team.sendMessage({ from: 'lead', target: 'remote', message: 'Go', delivery: 'wakeup' })
  transport.send = send
  unlink()
  unlink()
  const close = team.close()
  const sharedClose = close === team.close()
  await close
  let sessionError: unknown
  try { team.session('lead') } catch (error) { sessionError = (error as { code: string }).code }
  const report = await runtime.close()
  return { events, memberNames: team.memberNames, sharedClose, sessionError, status: message.status,
    result: 'result' in message ? message.result : null,
    component: report.components.find(item => item.kind === 'agent-team') }
}

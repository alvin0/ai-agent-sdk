import { A2A_PROTOCOL_VERSION, Role, type SendMessageRequest } from '@a2a-js/sdk'
import { DefaultExecutionEventBus, RequestContext, ServerCallContext } from '@a2a-js/sdk/server'
import { defineAgent, type AgentSession } from '@alvin0/ai-agent-sdk-core/agent'
import { DefinedAgentA2AExecutor } from '@alvin0/ai-agent-sdk-a2a/server'

export async function recordExecutorSessions() {
  const agent = defineAgent({ id: 'session-fixture', provider: 'offline', model: 'fixture', instructions: 'Reply.' })
  const trace: unknown[] = []
  let created = 0
  const executor = new DefinedAgentA2AExecutor({
    agent, exposeInternalErrors: true,
    createSession(context) {
      trace.push(['create', context.contextId, ++created])
      return { run: async () => {
        trace.push('run')
        return { text: 'completed', outcome: { completed: true, reason: { kind: 'completed' } } }
      } } as unknown as AgentSession
    },
  })
  const request = (taskId: string, contextId: string) => {
    const envelope: SendMessageRequest = { tenant: '', configuration: undefined, metadata: undefined,
      message: { messageId: taskId, taskId: '', contextId, role: Role.ROLE_USER,
        parts: [{ content: { $case: 'text', value: 'work' }, mediaType: 'text/plain', filename: '', metadata: undefined }],
        metadata: undefined, extensions: [], referenceTaskIds: [] } }
    return new RequestContext(envelope, taskId, contextId, new ServerCallContext({ requestedVersion: A2A_PROTOCOL_VERSION }))
  }
  const execute = async (taskId: string, contextId: string) => {
    const bus = new DefaultExecutionEventBus()
    bus.on('event', event => {
      trace.push([taskId, event.kind, event.kind === 'statusUpdate' ? event.data.status?.state : null])
    })
    await executor.execute(request(taskId, contextId), bus)
  }
  try {
    await execute('first', 'shared')
    await execute('second', 'shared')
    await execute('third', 'other')
    trace.push(await executor.disposeWithReport())
    trace.push(await executor.disposeWithReport())
    await execute('late', 'shared')
    return trace
  } finally {
    await executor.dispose()
  }
}

import { Role, type Message, type SendMessageRequest } from '@a2a-js/sdk'
import type { Client } from '@a2a-js/sdk/client'
import { linkA2AAgent } from '@alvin0/ai-agent-sdk-a2a/client'

export async function recordClientLink() {
  const requests: unknown[] = []
  let removals = 0
  const client = {
    async sendMessage(request: SendMessageRequest): Promise<Message> {
      requests.push({
        request: JSON.parse(JSON.stringify(request)),
        hasPartMetadata: Object.hasOwn(request.message!.parts[0]!, 'metadata'),
        hasPushConfig: Object.hasOwn(request.configuration!, 'taskPushNotificationConfig'),
      })
      return {
        messageId: 'reply', contextId: 'remote-context', taskId: '', role: Role.ROLE_AGENT,
        parts: [{ content: { $case: 'text', value: 'ok' }, mediaType: 'text/plain', filename: '', metadata: undefined }],
        extensions: [], referenceTaskIds: [], metadata: undefined,
      }
    },
  } as unknown as Client
  const linked = await linkA2AAgent({ linkAgent: () => () => { removals++ } }, {
    name: 'peer', client, agentId: 'remote', historyLength: 3, streaming: false,
  })
  const result = await linked.link.send({
    teamId: 'team', sender: 'lead', senderAgentId: 'lead-id', messageId: 'first',
    content: [{ type: 'text', text: 'hello' }],
  })
  await linked.link.send({
    teamId: 'team', sender: 'lead', senderAgentId: 'lead-id', messageId: 'second',
    content: [{ type: 'text', text: 'again' }],
  })
  const unlinked = [linked.unlinkWithReport(), linked.unlinkWithReport()]
  linked.unlink()
  return { requests, result, unlinked, removals }
}

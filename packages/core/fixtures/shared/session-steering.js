/** Exercises queued user input through the installed public session APIs. */
export async function assertSessionSteering({ ModelAdapter, ModelRegistry, defineAgent }) {
  let session
  let snapshot
  const questions = []
  class SteeringAdapter extends ModelAdapter {
    async * stream(request) {
      questions.push(dialogue(request.messages))
      if (questions.length === 1) {
        session.inject('Second question')
        snapshot = session.snapshot()
        if (dialogue(session.history.messages()).includes('Second question')) {
          throw new Error('queued steering appeared in live history before the active round settled')
        }
      }
      yield { type: 'block-end', index: 0, block: {
        type: 'text', text: questions.length === 1 ? 'First answer' : 'Second answer',
      } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(['steering'], new SteeringAdapter())
  const agent = defineAgent({ id: 'steering', provider: 'steering', model: 'fixture',
    mode: 'basic', instructions: 'Respond to each question.', compaction: false })
  session = agent.createSession({ registry })
  const result = await session.run('First question')
  const restored = agent.resumeSession({ registry, snapshot: JSON.parse(JSON.stringify(snapshot)) })
  if (questions.length !== 2 || questions[1]?.slice(-2).join(',') !== 'First answer,Second question'
    || result.text !== 'Second answer' || session.hasUnansweredInput()
    || dialogue(restored.history.messages()).at(-1) !== 'Second question') {
    throw new Error('queued steering changed ordering, answer, or snapshot recovery')
  }
  return true
}

function dialogue(messages) {
  return messages.filter(message => message.source.kind !== 'app')
    .map(message => message.content.map(block => block.type === 'text' ? block.text : '').join(''))
}

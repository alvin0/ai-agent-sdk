import { acceptedCompletionInstruction } from '../../../../packages/core/src/agent/mode/support/completion.ts'
import { appendOrphanMarkerPrompt, appendSelfCheckPrompt } from '../../../../packages/core/src/agent/mode/run-agent-hooks.ts'
import { parseUserInput, requestUserInputSchema } from '../../../../packages/core/src/agent/mode/support/user-input-contract.ts'
import { managedDepth, managedWorkerInstructions } from '../../../../packages/core/src/agent/team/managed-capabilities.ts'

export function replayControls() {
  const historyText = (append: (history: never) => void) => {
    let captured: string | undefined
    append({ append(event: { message: { content: { text: string }[] } }) {
      captured = event.message.content[0]?.text
    } } as never)
    return captured
  }
  return {
    accept: acceptedCompletionInstruction({} as never),
    acceptWithDraft: acceptedCompletionInstruction({ draftAnswer: 'existing answer' } as never),
    orphan: historyText(appendOrphanMarkerPrompt),
    check: historyText(history => appendSelfCheckPrompt(history, {} as never)),
    checkInput: historyText(history => appendSelfCheckPrompt(history, { completionInvalidated: 'input' } as never)),
    checkTool: historyText(history => appendSelfCheckPrompt(history, { completionInvalidated: 'tool' } as never)),
    userInputSchema: requestUserInputSchema(),
    worker: managedWorkerInstructions('fixture', undefined),
    workerRole: managedWorkerInstructions('fixture', { name: 'reader', description: 'Read only' }),
  }
}

export function replayUserInput(): unknown[] {
  const base = { id: 'pick_one', header: 'Choice', question: 'Choose?', options: [
    { label: 'First', description: 'One thing' }, { label: 'Second', description: 'Another' },
  ] }
  return [
    null, {}, { questions: [base] }, { questions: [base, base] },
    { questions: [{ ...base, id: 'No' }] }, { questions: [{ ...base, header: '\uFEFF ' }] },
    { questions: [{ ...base, options: [base.options[0]] }] },
  ].map(input => {
    try { return { input, result: parseUserInput(input) } }
    catch (error) { return { input, error: (error as Error).message } }
  })
}

export function replayDepth() {
  return [{}, { depth: 2 }, { maxDepth: 0 }, { depth: -1 }, { maxDepth: 0.5 }].map(input => {
    try { return { input, result: managedDepth(input) } }
    catch (error) { return { input, error: (error as Error).message } }
  })
}

export async function replayTeamValidation() {
  const managed = await import('../../../../packages/core/src/agent/team/managed-validation.ts')
  const a2a = await import('../../../../packages/core/src/agent/team/common.ts')
  return [
    ['name', 'Worker-1', undefined], ['name', '_worker', undefined], ['name', ' x ', undefined],
    ['name', 'x'.repeat(129), undefined], ['nonEmpty', '\uFEFF ', undefined],
    ['bounded', '😀😀', 7], ['bounded', 'é', 2], ['bounded', 'abc', 2],
    ['positive', 0, undefined], ['positive', 2, undefined],
    ['object', [], undefined], ['object', { flag: true }, undefined],
  ].flatMap(([kind, input, limit]) => [false, true].map(local => {
    const api = local ? managed : a2a
    try {
      const result = kind === 'name' ? api.memberName(input)
        : kind === 'bounded' ? api.boundedString(input, 'fixture', limit as number)
          : kind === 'positive' ? api.positiveInteger(input as number, 'fixture')
            : kind === 'object' ? api.object(input, 'fixture') : api.nonEmpty(input, 'fixture')
      return { kind, input, limit, local, result }
    } catch (error) { return { kind, input, limit, local, error: (error as Error).message } }
  }))
}

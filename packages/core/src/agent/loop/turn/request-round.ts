import { modelRound } from './model-round.ts'

export interface RequestRetryState {
  reconcileProgramContext?: (step: number) => Promise<void>
  consecutiveFailures: number
  grantedRetries: number
}

export async function requestModelRound(
  state: RequestRetryState, input: Parameters<typeof modelRound>[0]
): ReturnType<typeof modelRound> {
  await state.reconcileProgramContext?.(input.step - 1)
  const round = await modelRound(input)
  if (round.finish.kind === 'error') state.consecutiveFailures++
  else if (round.finish.kind !== 'aborted') state.consecutiveFailures = 0
  return round
}

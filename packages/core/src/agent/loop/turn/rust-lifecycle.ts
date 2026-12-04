import type { TurnOutcome } from '../types.ts'
import type { TurnDriver } from '../../../internal/rust-runtime/index.ts'
import {
  beginFinalizeWindow, canContinueWork, completionCandidate, needsTerminalRecheck, recheckTerminalAnswer,
  terminalCandidate,
} from './completion.ts'
import { continueAfterTurnHook } from './outcome.ts'
import type { TurnState } from './state.ts'
import { ensureTerminalAnswer } from './terminal-answer.ts'
import { canStartWorkRound, dispatchWorkRound, prepareWorkRound, requestRound } from './work-step.ts'

// The binding protocol consumes numbers so messages, tools, and thrown values stay in the JS host.
const Action = {
  RequestWorkRound: 1,
  DispatchTools: 2,
  OpenFinalizeWindow: 3,
  BeforeCompletion: 4,
  EnsureTerminalAnswer: 5,
  AfterTurn: 6,
  RecheckTerminalAnswer: 7,
  Finish: 8,
  Yield: 9,
} as const

const Feedback = {
  Start: 0,
  Continue: 1,
  Stop: 2,
  Dispatch: 3,
  Yield: 4,
} as const

type Feedback = typeof Feedback[keyof typeof Feedback]

type WorkRound = Awaited<ReturnType<typeof requestRound>>
type Host = { state: TurnState; pending: WorkRound | undefined; candidate?: TurnOutcome; canContinue: boolean }
type Commands = Partial<Record<number, (host: Host) => Feedback | Promise<Feedback>>>

async function requestWorkRound(host: Host): Promise<Feedback> {
  const { state } = host
  if (!canStartWorkRound(state) || !await prepareWorkRound(state)) return Feedback.Stop
  const round = await requestRound(state)
  if (round.decision.kind === 'retry') return Feedback.Continue
  if (round.decision.kind === 'stop') {
    state.reason = round.decision.reason
    return Feedback.Stop
  }
  host.pending = round
  return Feedback.Dispatch
}

async function dispatchTools(host: Host): Promise<Feedback> {
  const pending = host.pending
  if (pending === undefined) throw new Error('Rust turn driver dispatched without a work round')
  host.pending = undefined
  return await dispatchWorkRound(host.state, pending.round, pending.step) ? Feedback.Continue : Feedback.Stop
}

function decisionFeedback(action: 'continue' | 'yield' | 'end'): Feedback {
  if (action === 'yield') return Feedback.Yield
  return action === 'continue' ? Feedback.Continue : Feedback.Stop
}

async function beforeCompletion(host: Host): Promise<Feedback> {
  const completion = await completionCandidate(host.state)
  if (completion.action === 'yield') host.candidate = completion.candidate
  return decisionFeedback(completion.action)
}

async function afterTurn(host: Host): Promise<Feedback> {
  const { state } = host
  const candidate = terminalCandidate(state)
  const canContinue = canContinueWork(state)
  const action = await continueAfterTurnHook(state.options, state.signal, candidate, canContinue)
  if (action === 'continue') state.reason = undefined
  else host.candidate = candidate
  host.canContinue = canContinue
  return decisionFeedback(action)
}

function recheckAfterTurn(host: Host): Feedback | Promise<Feedback> {
  const { state } = host
  if (!needsTerminalRecheck(state, host.canContinue)) return Feedback.Stop
  return recheckTerminalAnswer(state).then(candidate => {
    host.candidate = candidate
    return Feedback.Stop
  })
}

const commands: Commands = {
  [Action.RequestWorkRound]: requestWorkRound,
  [Action.DispatchTools]: dispatchTools,
  [Action.OpenFinalizeWindow]: ({ state }) => beginFinalizeWindow(state) ? Feedback.Continue : Feedback.Stop,
  [Action.BeforeCompletion]: beforeCompletion,
  [Action.EnsureTerminalAnswer]: ({ state }) => ensureTerminalAnswer(state).then(() => Feedback.Continue),
  [Action.AfterTurn]: afterTurn,
  [Action.RecheckTerminalAnswer]: recheckAfterTurn,
}

export async function driveRustLifecycle(state: TurnState, driver: TurnDriver): Promise<TurnOutcome> {
  const host: Host = { state, pending: undefined, canContinue: false }
  try {
    let action = driver.advance(Feedback.Start)
    while (action !== Action.Finish && action !== Action.Yield) {
      const command = commands[action]
      if (command === undefined) throw new Error(`Unknown Rust turn action: ${action}`)
      const result = command(host)
      action = driver.advance(typeof result === 'number' ? result : await result)
    }
    if (host.candidate === undefined) throw new Error('Rust turn driver completed without an outcome')
    return action === Action.Yield ? { ...host.candidate, yielded: true } : host.candidate
  } finally {
    driver.free?.()
  }
}

import { expect, it } from 'vitest'
import { submissions, replayCompletion, progressCases, replayProgress } from '../fixtures/parity/deep-mode/replay.ts'
import submissionRecording from '../fixtures/parity/deep-mode/submission.json'
import progressRecording from '../fixtures/parity/deep-mode/progress.json'

it('replays TypeScript deep-mode submission validation', () => {
  expect(submissions.map(input => ({ input, ...replayCompletion(input) }))).toEqual(submissionRecording)
})

it('replays TypeScript deep-mode completion transitions', () => {
  expect(progressCases.map(replayProgress)).toEqual(progressRecording)
})

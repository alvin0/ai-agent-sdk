import { expect, it } from 'vitest'
import board from '../fixtures/parity/team/collaboration.json'
import args from '../fixtures/parity/team/arguments.json'
import coordination from '../fixtures/parity/team/coordination.json'
import composed from '../fixtures/parity/team/composed.json'
import pages from '../fixtures/parity/team/result-page.json'
import receipts from '../fixtures/parity/team/receipts.json'
import { replayBoard, type BoardStep } from '../fixtures/parity/team/collaboration-replay.ts'
import { replayResultPages } from '../fixtures/parity/team/result-page-replay.ts'
import { replayReceipts, type ReceiptStep } from '../fixtures/parity/team/receipt-replay.ts'
import { replayCoordination, type CoordinationStep } from '../fixtures/parity/team/coordination-replay.ts'
import { replayComposed, type ComposeMember } from '../fixtures/parity/team/composed-replay.ts'
import { replayArguments, type ArgStep } from '../fixtures/parity/team/arguments-replay.ts'
import type { AgentTeamMember } from '../../packages/core/src/agent/team/types.ts'

it.each(board)('replays the TypeScript collaboration board schedule for seed $seed', async ({ steps, expected }) => {
  expect(await replayBoard(steps as BoardStep[])).toEqual(expected)
})

it.each(pages)('replays the TypeScript result pages for seed $seed', async ({ member, pages, expected }) => {
  expect(await replayResultPages(member as AgentTeamMember, pages)).toEqual(expected)
})

it.each(receipts)('replays the TypeScript result claims for seed $seed', ({ steps, expected }) => {
  expect(replayReceipts(steps as ReceiptStep[])).toEqual(expected)
})

it.each(coordination)('replays the TypeScript coordination schedule for seed $seed', ({ steps, expected }) => {
  expect(replayCoordination(steps as CoordinationStep[])).toEqual(expected)
})

it.each(composed)('replays TypeScript defined-team composition for seed $seed', async ({ members, expected }) => {
  expect(await replayComposed(members as ComposeMember[])).toEqual(expected)
})

it.each(args)('replays the TypeScript team tool arguments for seed $seed', ({ steps, expected }) => {
  expect(replayArguments(steps as ArgStep[])).toEqual(expected)
})

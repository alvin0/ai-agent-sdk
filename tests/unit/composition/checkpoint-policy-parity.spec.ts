import { describe, expect, it } from 'vitest'
import { reportStatus, weakerBoundary } from '../../../packages/core/src/composition/delivery/checkpoint-policy.ts'
import type { ObservationBoundary } from '../../../packages/core/src/observation/index.ts'
import recording from '../../fixtures/parity/composition/checkpoint-policy.json'

describe('recorded checkpoint policy', () => {
  it.each(recording.statuses)('reports complete=$complete and required=$required', row => {
    expect(reportStatus(row.complete, row.required)).toBe(row.result)
  })

  it.each(recording.boundaries)('selects the weaker of $left and $right', row => {
    expect(weakerBoundary(row.left as ObservationBoundary, row.right as ObservationBoundary)).toBe(row.result)
  })
})

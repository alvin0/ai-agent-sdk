import { validateIntegrationEvidence } from '../../../../packages/core/src/composition/logging/integration.ts'
import type { JsonObject } from '../../../../packages/core/src/primitives/index.ts'

export function replayIntegrationEvidence(rows: readonly JsonObject[]) {
  return rows.map(row => {
    try { return validateIntegrationEvidence(row) }
    catch (error) {
      if (!(error instanceof TypeError)) throw error
      return { name: error.name, message: error.message }
    }
  })
}

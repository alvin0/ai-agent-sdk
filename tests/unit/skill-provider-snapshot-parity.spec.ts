import { expect, it } from 'vitest'
import {
  captureSkillCatalogSnapshot, captureSkillReference,
} from '../../packages/core/src/agent/skill/provider/snapshot.ts'
import recording from '../fixtures/parity/skill/provider-snapshot.json'

it.each(recording.rows.map((row, index) => [row, recording.outcomes[index]] as const))(
  'replays descriptor-based provider snapshot %#', (row, expected) => {
    const diagnostics: string[] = []
    try {
      const value = row.kind === 'catalog' ? captureSkillCatalogSnapshot(
        { id: 'fixture' } as Parameters<typeof captureSkillCatalogSnapshot>[0],
        row.input,
        { ...row.hints!, onDiagnostic(result) { diagnostics.push(result.reason) } },
      ) : captureSkillReference(row.input)
      expect({ value, diagnostics }).toEqual(expected)
    } catch (failure) {
      const { name, message, code } = failure as Error & { code?: string }
      expect({ error: { name, message, code }, diagnostics }).toEqual(expected)
    }
  },
)

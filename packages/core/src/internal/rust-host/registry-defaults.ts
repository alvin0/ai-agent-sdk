import type { RuntimeDefaults } from '../../contract/model-info.ts'
import { deepFreeze } from '../../primitives/freeze.ts'
/** Copy the selected properties while retaining getter order and opaque elements. */
export function captureRuntimeDefaults(defaults: RuntimeDefaults,
  run: (dispatch: (kind: string, key: unknown) => unknown) => void): RuntimeDefaults {
  const result: Record<string, unknown> = {}
  run((kind, rawKey) => {
    if (kind === 'modalitiesLength') return defaults.inputModalities!.length
    if (kind === 'uniqueModalities') return new Set(defaults.inputModalities).size
    const key = rawKey as keyof RuntimeDefaults
    const value = defaults[key]
    if (kind === 'present') return value !== undefined
    if (kind === 'number') return typeof value === 'number' ? value : null
    if (kind === 'copyList') result[key] = [...value as readonly string[]]
    if (kind === 'copy') result[key] = value
    return undefined
  })
  return deepFreeze(result)
}

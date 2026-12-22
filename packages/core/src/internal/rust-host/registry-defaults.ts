import { toolFlow } from './tool-host-contract.ts'
import type { RuntimeDefaults } from '../../contract/model-info.ts'
import { deepFreeze } from '../../primitives/freeze.ts'
/** Copy the selected properties while retaining getter order and opaque elements. */
export function captureRuntimeDefaults(defaults: RuntimeDefaults,
  run: (dispatch: (kind: string, key: unknown) => unknown) => void): RuntimeDefaults {
  return toolFlow('defaults', defaults, run, { deepFreeze, copy: (list: readonly string[]) => [...list] })
}

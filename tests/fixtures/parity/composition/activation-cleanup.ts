import { ProviderActivationHost } from '../../../../packages/core/src/composition/provider/activation-host.ts'
import type { ProviderRegistration } from '../../../../packages/core/src/composition/provider/activation.ts'
import { CLOSED_RUNTIME_LOGGER } from '../../../../packages/core/src/logging/types.ts'

export function activationCleanupScenario(): unknown {
  const trace: string[] = []
  const installed: ProviderRegistration[] = []
  const host = new ProviderActivationHost({
    provider: { id: 'embeddings', routes: ['first', 'second'] }, logger: CLOSED_RUNTIME_LOGGER,
    options: {}, installed, index: 0, embedding: true,
  })
  host.install(() => {
    host.setup(() => {
      for (const route of ['first', 'second']) {
        host.registerRoutes([route], () => {
          trace.push('register:' + route)
          return Object.assign(() => { trace.push('release:' + route) }, { replace() {} })
        })
      }
      return () => {
        trace.push('cleanup')
        return {
          get then() {
            trace.push('get:then')
            return (_resolve: unknown, reject: (reason: unknown) => void) => {
              trace.push('call:then')
              reject('cleanup rejected')
            }
          },
        }
      }
    })
    return undefined
  })
  const registration = installed[0]!
  const report = registration.close()
  return { trace, report, reused: registration.close() === report,
    frozen: Object.isFrozen(report) && Object.isFrozen(report.error) }
}

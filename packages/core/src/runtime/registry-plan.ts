/** The Rust plan grants an exact, immutable set of routes in a fresh registry.
 * References stay local so that arbitrary setup, replacements and middleware
 * still pass through their ordinary admission points. */
type InstallAction = 'stage' | 'setup' | 'prepare' | 'commit' | 'notify'
type ReleaseAction = 'remove' | 'notify' | 'cleanup'
type Schedule = {
  install: readonly { action: InstallAction; failure?: 'rollback' }[]
  uninstall: readonly ReleaseAction[]
}

export type ProviderPlan = {
  order: number[]
  catalog: number[][]
  schedule: Schedule
  invalidNameLength: number
  ready: string
}

export type RegistrationPlan = {
  routes: readonly string[]
  schedule: Schedule
  invalidNameLength: number
  ready: string
}

const declarations = new WeakMap<object, RegistrationPlan>()
const ordering = new WeakMap<object, number[]>()

export function rememberPlans<T extends readonly { routes: readonly string[] }[]>(providers: T, plan: ProviderPlan) {
  const { schedule, ready, invalidNameLength } = plan
  ordering.set(providers, plan.order)
  for (const index of plan.order) {
    const provider = providers[index]!
    const routes = Object.freeze(plan.catalog[index]!.map(slot => provider.routes[slot]!))
    declarations.set(provider, { schedule, routes, ready, invalidNameLength })
  }
  return providers
}

export function plannedOrder(providers: object) { return ordering.get(providers) }
export function registrationPlan(provider: object) { return declarations.get(provider) }

export function bindPlan<T extends object>(provider: object, plugin: T): T {
  const plan = registrationPlan(provider)
  if (plan) declarations.set(plugin, plan)
  return plugin
}

export function performInstallation(schedule: Schedule | undefined, effect: (action: string) => void) {
  if (!schedule) return false
  for (const { action, failure } of schedule.install) {
    try { effect(action) }
    catch (error) {
      if (failure) effect(failure)
      throw error
    }
  }
  return true
}

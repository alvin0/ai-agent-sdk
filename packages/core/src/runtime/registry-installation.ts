import { performInstallation, registrationPlan, type RegistrationPlan } from './registry-plan.ts'
import type { ModelAdapter } from '../contract/adapter.ts'
import { ModelError, REGISTRY_ERROR_CODES } from '../errors/model-error.ts'
import { PLUGIN_ERROR_CODES, PluginError, type AdapterRegistrationHandle,
  type ModelProviderPlugin, type ModelProviderRegistrar,
  type PluginRegistrationHandle, type StreamMiddleware } from '../plugin/provider-plugin.ts'
import { releaseOnce } from '../primitives/release.ts'
import type { InstalledPlugin, PluginInstallationHost } from './registry-plugin.ts'
import type { RuntimeAdapterRegistration } from './model-stream.ts'
import { modelRuntimePolicy } from './require-runtime.ts'

type Staged = { active: boolean; routes: readonly string[]; adapter: ModelAdapter }
type Owner = { pluginId: string; family: string }
type Cleanup = () => void

function check(pluginId: string, facts: object, route?: string) {
  modelRuntimePolicy('pluginAdmission', facts, undefined, error => {
    switch (error.name) {
      case 'PluginId': return new PluginError(error.message, PLUGIN_ERROR_CODES.INSTALL_FAILED, pluginId)
      case 'PluginError': return new PluginError(`plugin "${pluginId}" ${error.message}`,
        PLUGIN_ERROR_CODES.INSTALL_FAILED, pluginId)
      case 'RouteConflict': return new ModelError(
        `an adapter for provider route "${route}" ${error.message}`, REGISTRY_ERROR_CODES.DUPLICATE_ADAPTER)
      case 'ModelError': return new ModelError(error.message, error.code!)
      default: return undefined
    }
  })
}

function name(value: unknown) {
  const nonempty = typeof value === 'string' && value.trim().length !== 0
  return { nonempty, trimmed: nonempty && value === value.trim() }
}

function identity(plugin: ModelProviderPlugin, host: PluginInstallationHost): Owner {
  const pluginId = typeof plugin?.id === 'string' ? plugin.id : ''
  check(pluginId, { kind: 'identity', name: name(pluginId), installed: host.plugins.has(pluginId) })
  const nonempty = typeof plugin.displayName === 'string' && plugin.displayName.trim().length !== 0
  check(pluginId, { kind: 'display', nonempty })
  check(pluginId, { kind: 'setup', callable: typeof plugin.setup === 'function' })
  const family = plugin.family ?? pluginId
  check(pluginId, { kind: 'family', name: name(family) })
  return Object.freeze({ pluginId, family })
}

// Iteration closes at the first conflict. Routes and middleware retain JS identity.
class Stage {
  private open = true
  private readonly adapters: Staged[] = []
  private readonly wrappers: { active: boolean; middleware: StreamMiddleware }[] = []
  constructor(private readonly host: PluginInstallationHost, private readonly owner: Owner,
    private readonly plan?: RegistrationPlan) {}

  private validate(routes: readonly string[], adapter: ModelAdapter, except?: Staged) {
    const occupied = new Set(this.adapters.filter(item => item.active && item !== except).flatMap(item => item.routes))
    for (const route of routes) {
      check(this.owner.pluginId, { kind: 'route', occupied: occupied.has(route) }, route)
    }
    this.host.prepareRoutes(routes, adapter, new Set(), this.owner)
  }

  private register(routes: readonly string[], adapter: ModelAdapter): AdapterRegistrationHandle {
    const { pluginId } = this.owner
    const granted = this.open && routes === this.plan?.routes && !this.adapters.length
    if (!granted) {
      check(pluginId, { kind: 'registrar', open: this.open })
      check(pluginId, { kind: 'register', empty: routes.length === 0 })
    }
    const item = { active: true, routes: granted ? routes : [...routes], adapter }
    if (granted) this.host.prepareRoutes(routes, adapter, new Set(), this.owner)
    else this.validate(routes, adapter)
    this.adapters.push(item)
    const handle = (() => { if (this.open) item.active = false }) as AdapterRegistrationHandle
    handle.replace = next => {
      check(pluginId, { kind: 'replace', open: this.open, active: item.active })
      this.validate(next, adapter, item)
      item.routes = [...next]
    }
    return handle
  }

  private use(middleware: StreamMiddleware) {
    const { pluginId } = this.owner
    check(pluginId, { kind: 'registrar', open: this.open })
    check(pluginId, { kind: 'middleware', callable: typeof middleware === 'function' })
    const item = { active: true, middleware }
    this.wrappers.push(item)
    return () => { if (this.open) item.active = false }
  }

  setup(plugin: ModelProviderPlugin): Cleanup | undefined {
    const { pluginId } = this.owner
    const registrar: ModelProviderRegistrar = {
      registerAdapter: (routes, adapter) => this.register(routes, adapter),
      use: middleware => this.use(middleware),
    }
    try {
      const value = plugin.setup(registrar)
      const thenable = contain(value)
      if (!this.plan || thenable) {
        check(pluginId, { kind: 'result', thenable, absent: value === undefined,
          callable: typeof value === 'function' })
      }
      return typeof value === 'function' ? value : undefined
    } catch (error) {
      if (error instanceof PluginError && error.code === PLUGIN_ERROR_CODES.INSTALL_FAILED) throw error
      throw failure(pluginId, 'setup failed', error)
    } finally { this.open = false }
  }

  prepare(cleanup?: Cleanup): InstalledPlugin {
    const registrations: RuntimeAdapterRegistration[] = []
    const routes = new Set<string>()
    for (const item of this.adapters) {
      if (!item.active) continue
      for (const route of item.routes) {
        if (item.routes !== this.plan?.routes) {
          check(this.owner.pluginId, { kind: 'route', occupied: routes.has(route) }, route)
        }
        routes.add(route)
      }
      registrations.push(...this.host.prepareRoutes(item.routes, item.adapter, new Set(), this.owner))
    }
    const middleware = this.wrappers.filter(item => item.active).map(item => item.middleware)
    return { routes, registrations, middleware, ...cleanup === undefined ? {} : { cleanup } }
  }
}

function contain(value: unknown) {
  if ((typeof value !== 'object' || value === null) && typeof value !== 'function') return false
  try {
    if (typeof Reflect.get(value, 'then') !== 'function') return false
    void Promise.resolve(value).catch(() => undefined)
  } catch { /* The thenable cannot escape setup or cleanup. */ }
  return true
}

function cleanupFailure(cleanup?: Cleanup): unknown {
  if (!cleanup) return
  try {
    if (contain(cleanup())) return new TypeError('plugin cleanup must be synchronous')
  } catch (error) { return error }
  return undefined
}

function failure(id: string, reason: string, error: unknown, extra?: unknown) {
  const causes = [error, extra].filter(cause => cause !== undefined)
  const cause = causes.length <= 1 ? causes[0] : new AggregateError(causes, `plugin ${id} install cleanup failed`)
  return new PluginError(`plugin "${id}" ${reason}`, PLUGIN_ERROR_CODES.INSTALL_FAILED, id,
    cause === undefined ? undefined : { cause })
}

function commit(host: PluginInstallationHost, pluginId: string, entry: InstalledPlugin) {
  for (const registration of entry.registrations) host.adapters.set(registration.provider.id, registration)
  host.middleware.push(...entry.middleware)
  host.plugins.set(pluginId, entry)
}

function remove(host: PluginInstallationHost, pluginId: string, entry: InstalledPlugin) {
  host.plugins.delete(pluginId)
  for (const current of entry.registrations) {
    if (host.adapters.get(current.provider.id) === current) host.adapters.delete(current.provider.id)
  }
  for (const wrapper of [...entry.middleware].reverse()) {
    const index = host.middleware.lastIndexOf(wrapper)
    if (index >= 0) host.middleware.splice(index, 1)
  }
}

function disposer(host: PluginInstallationHost, pluginId: string, entry: InstalledPlugin, plan?: RegistrationPlan) {
  const perform = (action: string) => {
    if (action === 'remove') return remove(host, pluginId, entry)
    if (action === 'notify') return host.emitAdaptersUpdated()
    const error = cleanupFailure(entry.cleanup)
    if (error === undefined) return
    const message = `plugin "${pluginId}" cleanup failed`
    throw new PluginError(message, PLUGIN_ERROR_CODES.CLEANUP_FAILED, pluginId,
      { cause: new AggregateError([error], message) })
  }
  const dispose = releaseOnce(() => {
    if (plan) plan.schedule.uninstall.forEach(perform)
    else modelRuntimePolicy('uninstallPlugin', null, perform)
  }) as PluginRegistrationHandle
  Object.defineProperty(dispose, 'pluginId', { value: pluginId, enumerable: true })
  return dispose
}

/** Keep user objects local through setup, revalidation, publication and rollback. */
export function installBoundPlugin(plugin: ModelProviderPlugin, host: PluginInstallationHost) {
  const plan = registrationPlan(plugin)
  const owner = plan && !host.plugins.has(plugin.id)
    ? Object.freeze({ pluginId: plugin.id, family: plugin.family! }) : identity(plugin, host)
  const { pluginId } = owner
  let stage: Stage
  let entry: InstalledPlugin
  let cleanup: Cleanup | undefined
  let failed: unknown
  const perform = (action: string) => {
    switch (action) {
      case 'stage': stage = new Stage(host, owner, plan); break
      case 'setup': cleanup = stage.setup(plugin); break
      case 'prepare':
        try { entry = stage.prepare(cleanup) } catch (error) { failed = error; throw error }
        break
      case 'rollback': throw failure(pluginId, 'commit validation failed', failed, cleanupFailure(cleanup))
      case 'commit': return commit(host, pluginId, entry)
      case 'notify': return host.emitAdaptersUpdated()
    }
  }
  if (!performInstallation(plan?.schedule, perform)) modelRuntimePolicy('installPlugin', null, perform)
  return disposer(host, pluginId, entry!, plan)
}

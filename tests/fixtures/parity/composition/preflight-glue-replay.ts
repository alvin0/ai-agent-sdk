import * as exporter from '../../../../packages/core/src/composition/exporter/preflight.ts'
import * as provider from '../../../../packages/core/src/composition/provider/preflight.ts'

export function recordPreflightGlue() {
  const calls: string[] = []
  const source = {
    kind: 'model-provider-plugin', apiVersion: 1, id: 'fixture', displayName: 'Fixture', routes: ['alias'],
    defaultModel: { provider: 'alias', id: 'model' },
    get setup() {
      calls.push('read setup')
      return function (this: unknown) { calls.push(this === source ? 'provider receiver' : 'wrong receiver') }
    },
  }
  const output = {
    kind: 'observation-exporter', apiVersion: 1, id: 'fixture-exporter', supportedBoundaries: ['none'],
    get export() {
      calls.push('read export')
      return function (this: unknown) { calls.push(this === output ? 'exporter receiver' : 'wrong receiver') }
    },
  }
  const generation = provider.preflightProviderIdentities([source], 'alias')
  const delivery = exporter.preflightExporterIdentities([
    { exporter: output, boundary: 'none', ownership: 'owned', requirement: 'best-effort' },
  ])
  const before = calls.slice()
  const models = provider.captureProviderMethods(generation)
  const exporters = exporter.captureExporterMethods(delivery)
  Reflect.apply(models[0]!.setup, undefined, [])
  Reflect.apply(exporters[0]!.exporter.export, undefined, [])
  return {
    generation, delivery, before, calls,
    memoized: provider.captureProviderMethods(generation) === models && exporter.captureExporterMethods(delivery) === exporters,
  }
}

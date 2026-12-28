import { libraryBuild, type LibraryBuildOptions } from '../../scripts/build-config.ts'

const entry = {
  index: 'src/index.ts',
  observability: 'src/observability/index.ts',
  embedding: 'src/embedding/index.ts',
  agent: 'src/agent-public.ts',
  memory: 'src/memory.ts',
  provider: 'src/provider.ts',
  skills: 'src/skills.ts',
  tools: 'src/tools.ts',
  'internal/rust-host/index': 'src/internal/rust-host/index.ts',
  'internal/rust-runtime/index': 'src/internal/rust-runtime/index.ts',
}

const core = {
  runtime: 'universal',
  minify: true,
  root: 'src',
} satisfies Omit<LibraryBuildOptions, 'entry'>

// Preserve the declaration paths used by existing consumers when source moves.
const declarationPaths = new Map([
  ['/contract/collaboration-types.d.ts', 'agent/team/collaboration-types.d.ts'],
  ['/agent/loop/event-types.d.ts', 'agent/loop/events.d.ts'],
  ['/agent/loop/schedule-host.d.ts', 'agent/loop/schedule.d.ts'],
  ['/agent/mode/run-agent-contract.d.ts', 'agent/mode/run-agent.d.ts'],
  ['/agent/define/session-contract.d.ts', 'agent/define/session/types.d.ts'],
  ['/agent/tool/pipeline-contract.d.ts', 'agent/tool/pipeline.d.ts'],
  ['/internal/rust-host/agent-hook-registry.d.ts', 'agent/hooks/registry.d.ts'],
])

export default [
  libraryBuild({
    ...core,
    entry: {
      ...entry,
      // Keep the runtime singleton in its entry across module resets.
      'internal/rust-runtime/member-error': 'src/internal/rust-runtime/member-error.ts',
      'agent/define/session': 'src/agent/define/session.ts',
      'agent/history/history': 'src/agent/history/history.ts',
      'agent/loop/tool-call-support': 'src/agent/loop/tool-call-support.ts',
      'agent/loop/turn/cancellation': 'src/agent/loop/turn/cancellation.ts',
      'agent/loop/turn/content': 'src/agent/loop/turn/content.ts',
      'agent/team/managed': 'src/agent/team/managed.ts',
      'agent/team/team': 'src/agent/team/team.ts',
      'agent/team/team-results': 'src/agent/team/team-results.ts',
      'agent/tool/pipeline-support': 'src/agent/tool/pipeline-support.ts',
      'agent/tool/pipeline-authorization': 'src/agent/tool/pipeline-authorization.ts',
      'stream/assembler': 'src/stream/assembler.ts',
    },
    dts: false,
  }),
  libraryBuild({
    ...core,
    entry,
    unbundle: true,
    dts: { emitDtsOnly: true },
    outputOptions(options) {
      return {
        ...options,
        // Declaration traversal can visit composition through the runtime host.
        // Keep the provider barrel's registry import with the plugin contracts.
        plugins: [{
          name: 'provider-declaration-order',
          renderChunk(code, chunk) {
            if (chunk.fileName !== 'provider.d.ts') return
            const lines = code.split('\n')
            const registry = lines.findIndex(line => line.endsWith(' from "./runtime/registry.js";'))
            const plugin = lines.findIndex(line => line.endsWith(' from "./plugin/provider-plugin.js";'))
            if (plugin < 0 || registry <= plugin + 1) return
            lines.splice(plugin + 1, 0, ...lines.splice(registry, 1))
            return lines.join('\n')
          },
        }],
        entryFileNames(chunk) {
          const module = chunk.facadeModuleId?.replaceAll('\\', '/')
          for (const [source, target] of declarationPaths) {
            if (module?.endsWith(source)) return target
          }
          return typeof options.entryFileNames === 'function'
            ? options.entryFileNames(chunk)
            : options.entryFileNames ?? '[name].js'
        },
      }
    },
  }),
]

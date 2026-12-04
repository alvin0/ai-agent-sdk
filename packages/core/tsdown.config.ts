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
  'internal/rust-runtime/index': 'src/internal/rust-runtime/index.ts',
}

const core = {
  runtime: 'universal',
  minify: true,
  root: 'src',
} satisfies Omit<LibraryBuildOptions, 'entry'>

export default [
  libraryBuild({
    ...core,
    entry: {
      ...entry,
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
  }),
]

import { readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { corePackage } from './common.mts'

// Preserve the published barrel layout when changes to private implementations
// alter the declaration bundler's traversal order.
const order = {
  index: [
    ['agent/memory/token-estimator', 'async/settlement', 'http/api-key', 'http/attribution'],
    ['composition/exporter/types', 'composition/memory/config', 'composition/memory/definition', 'agent/skill/provider/definition'],
    ['embedding/usage', 'composition/provider/types'],
    ['composition/model-catalog/types', 'agent/tool/schema', 'composition/agent/types'],
    ['composition/exporter/definition', 'composition/agent/author'],
    [null, 'agent/tool/execution', 'agent/context/section'],
  ],
  agent: [
    ['agent/define/session', 'agent/team/collaboration-types'],
    ['composition/team/types', 'agent/tool/schema', 'composition/agent/types'],
    [null, 'composition/agent/author', 'agent/tool/execution', 'agent/loop/turn/terminal-answer',
      'agent/loop/schedule', 'agent/tool/json-write-guard', 'agent/tool/action-fusion'],
  ],
  tools: [
    ['agent/tool/action-fusion', 'agent/tool/json-write-guard'],
  ],
  observability: [
    ['composition/logging/logger', 'observability/types', 'composition/exporter/types'],
  ],
}
const from = /^import \{.*\} from "\.\/(.+)\.js";$/

for (const [entry, moves] of Object.entries(order)) {
  const path = resolve(corePackage, 'dist', entry + '.d.ts')
  const source = readFileSync(path, 'utf8')
  const lines = source.split('\n')
  for (const [anchor, ...paths] of moves) {
    const moved = new Map()
    for (const name of paths) {
      const index = lines.findIndex(line => from.exec(line)?.[1] === name)
      if (index >= 0) moved.set(name, lines.splice(index, 1)[0])
    }
    const target = anchor === null
      ? lines.findLastIndex(line => from.test(line)) + 1
      : lines.findIndex(line => from.exec(line)?.[1] === anchor)
    if (target < 0) throw new Error(`Cannot find declaration import '${anchor}' in ${entry}.d.ts`)
    lines.splice(target, 0, ...moved.values())
  }
  const output = lines.join('\n')
  if (output !== source) writeFileSync(path, output)
}

import { agentPolicy } from "./agent-policy.ts"
import type { TeamControlKind } from "./run-team-catalog.ts"
import { taskBoardPort } from "./run-task-board-port.ts"

export function teamBoard(...args: Parameters<typeof taskBoardPort>) {
  const { command, board, change } = taskBoardPort(...args)
  function parse(tool: TeamControlKind, input: unknown) {
    const action = agentPolicy<string | null>("teamPortTask", tool)
    if (action !== null) command({ kind: "parse", action, input })
    return input
  }
  return { board, parse, change }
}

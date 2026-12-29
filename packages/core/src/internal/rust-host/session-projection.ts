import type { ModelToolSchema, ToolSchema } from "../../contract/index.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import type { AgentDefinition } from "../../agent/define/definition.ts"
import { programRequestWidths } from "./run-model-input.ts"
import { toolSchema } from "./run-request.ts"
import { clarificationSchema, selfCheckSchema } from "./run-engine-schema.ts"
import { handles, projectCallable } from "./run-engine-session.ts"

type Tools = readonly ToolDefinition[]
type Schemas = readonly ModelToolSchema[]
export interface Surface {
  schemas: readonly ("callable" | "clarification" | "selfCheck")[]
  runtimeAfter?: string
  model: readonly ("native" | "schemas")[]
  program: readonly ("chosen" | "native" | "controls")[]
  question: ("chosen" | "question")[]
  trailing: number
}

const projectors = () => ({ clarificationSchema, selfCheckSchema, projectCallable, toolSchema })

// Each group is captured just before projection. A getter can change a later group, never its own snapshot.
export function projectSurface(layout: Surface, interactive: boolean, tools: Tools, native: Schemas,
  effects = projectors()) {
  const schemas: ToolSchema[] = []
  const boundary = new Map<string, number>()
  for (const section of layout.schemas) {
    switch (section) {
      case "callable":
        for (const item of effects.projectCallable(tools, effects.toolSchema)) schemas.push(item)
        break
      case "clarification": schemas.push(effects.clarificationSchema(interactive)); break
      case "selfCheck": schemas.push(effects.selfCheckSchema())
    }
    boundary.set(section, schemas.length)
  }
  const staticSchemaCount = layout.runtimeAfter === undefined ? undefined : boundary.get(layout.runtimeAfter)
  const groups = { schemas, native }
  const modelTools = layout.model.flatMap(section => handles<ModelToolSchema>(groups[section]))
  return { schemas, staticSchemaCount, modelTools }
}

interface Prepared {
  definition: AgentDefinition
  profile: { surface: Surface }
  schemas: Schemas
  inputs: { maxModelRequestBytes?: number }
  request: Parameters<typeof programRequestWidths>[1]
  forced?: string
}

export function projectTools(tools: Tools) {
  return tools.map(toolSchema)
}

export function projectProgram(drive: Prepared, catalog: { trailing: number; mode: string },
  tools: Tools, question: readonly ToolSchema[]) {
  const chosen = projectTools(tools)
  const controls = drive.schemas.slice(catalog.trailing)
  const groups = { chosen, controls, native: drive.definition.nativeTools, question }
  const layout = drive.profile.surface
  const all = layout.program.flatMap(section => handles<ModelToolSchema>(groups[section]))
  const result = { tools: handles(tools), schemas: chosen, allSchemas: all, mode: catalog.mode }
  const names = layout.question.flatMap(section => handles(groups[section]).map(item => item.name))
  const widths = programRequestWidths(drive.inputs.maxModelRequestBytes, drive.request, all, names, drive.forced)
  return Object.assign(result, widths)
}

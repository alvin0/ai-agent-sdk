import { isModeControl } from '../control-tools.ts'
import type { ToolInterceptor  } from '../../tool/pipeline.ts'
import { type ToolDefinition, type ToolExecutionMode  } from '../../tool/definition.ts'
import type { ToolCatalog  } from '../../tool/registry.ts'

export class CombinedToolCatalog implements ToolCatalog {
  private readonly definitions: ReadonlyMap<string, ToolDefinition>
  constructor(private readonly base: ToolCatalog | undefined, additions: readonly ToolDefinition[]) {
    const definitions = new Map<string, ToolDefinition>()
    for (const definition of additions) {
      if (base?.has(definition.name) || definitions.has(definition.name)) {
        throw new Error(`tool name "${definition.name}" is reserved by the selected agent mode`)
      }
      definitions.set(definition.name, definition)
    }
    this.definitions = definitions
  }
  get(name: string): ToolDefinition | undefined {
    // Validate when composing a run, never while reading its live catalog. Mode
    // controls keep ownership if the base changes mid-run; the next composition
    // rejects that collision before any model request. Keep enumeration consistent.
    return this.definitions.get(name) ?? this.base?.get(name)
  }
  has(name: string): boolean { return this.get(name) !== undefined }
  names(): readonly string[] {
    return [...(this.base?.names() ?? []).filter(name => !this.definitions.has(name)), ...this.definitions.keys()]
  }
  schemas() {
    const additions = [...this.definitions.values()].map(({ name, description, parameters }) => ({
      name, description, parameters: structuredClone(parameters),
    }))
    return [...(this.base?.schemas() ?? []).filter(tool => !this.definitions.has(tool.name)), ...additions]
  }
  executionMode(name: string, args: unknown): ToolExecutionMode {
    const definition = this.get(name)
    if (definition === undefined) return 'exclusive'
    try { return definition.isConcurrencySafe?.(args) === true ? 'parallel' : 'exclusive' }
    catch { return 'exclusive' }
  }
}

export function combineTools(base: ToolCatalog | undefined, additions: readonly ToolDefinition[]): ToolCatalog {
  return new CombinedToolCatalog(base, additions)
}

/** Control tools are host protocol, not application capabilities subject to tool policy. */
export function shieldControlTools(interceptors: readonly ToolInterceptor[]): readonly ToolInterceptor[] {
  return interceptors.map(interceptor => ({
    name: interceptor.name,
    ...interceptor.rewritesArguments === undefined ? {} : {
      rewritesArguments: call => !isModeControl(call.toolName) && interceptor.rewritesArguments!(call),
    },
    ...interceptor.permission === undefined ? {} : {
      permission: async (call, reason) => isModeControl(call.toolName) ? {} : interceptor.permission!(call, reason),
    },
    ...interceptor.denied === undefined ? {} : {
      denied: async (call, reason, by) => {
        if (!isModeControl(call.toolName)) await interceptor.denied!(call, reason, by)
      },
    },
    ...interceptor.before === undefined ? {} : {
      before: (call, next) => isModeControl(call.toolName) ? next() : interceptor.before!(call, next),
    },
    ...interceptor.around === undefined ? {} : {
      around: (call, next) => isModeControl(call.toolName) ? next() : interceptor.around!(call, next),
    },
    ...interceptor.after === undefined ? {} : {
      after: (call, result, next) => isModeControl(call.toolName) ? next() : interceptor.after!(call, result, next),
    },
  }))
}

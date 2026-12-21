/** Track SDK-owned controls across catalog construction and tool capture. */
const generated = new WeakSet<object>()
const validated = new WeakSet<object>()

export function markControl<T extends object>(tool: T): T {
  generated.add(tool)
  return tool
}

export function isGeneratedControl(tool: object): boolean {
  return generated.has(tool)
}

/** Register a frozen SDK control built from a validated definition and a typed implementation. */
export function markValidatedControl<T extends object>(tool: T): T {
  validated.add(tool)
  return markControl(tool)
}

export function isValidatedControl(tool: object): boolean {
  return validated.has(tool)
}

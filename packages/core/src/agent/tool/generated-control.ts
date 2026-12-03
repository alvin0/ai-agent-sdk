/** Track SDK-owned controls across catalog construction and tool capture. */
const generated = new WeakSet<object>()

export function markControl<T extends object>(tool: T): T {
  generated.add(tool)
  return tool
}

export function isGeneratedControl(tool: object): boolean {
  return generated.has(tool)
}

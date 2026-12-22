// Ask the engine to diagnose a nullish property read on native.
export function memberError(value: unknown, key: string): never {
  return (value as Record<string, never>)[key]!
}

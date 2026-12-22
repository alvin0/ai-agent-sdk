// Ask the engine to diagnose a nullish property read on native.
export function memberError(value: unknown, key: string): never {
  return (value as Record<string, never>)[key]!
}

// Capture the constructor at module initialization. Rust supplies the full
// source label even when the shipped JavaScript has renamed local variables.
memberError.TypeError = TypeError

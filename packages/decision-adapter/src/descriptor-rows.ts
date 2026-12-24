const holdsValue = (descriptor: PropertyDescriptor | undefined) =>
  descriptor !== undefined && 'value' in descriptor && descriptor.enumerable === true

// Capture descriptor facts in bulk without evaluating source getters.
export function descriptorRows(
  descriptors: PropertyDescriptorMap, remaining: number, length?: number,
): readonly [Uint8Array, unknown[]] {
  const keys = length === undefined ? Object.keys(descriptors) : undefined
  const count = Math.min(length ?? keys!.length, remaining)
  const flags = new Uint8Array(count)
  const values = new Array<unknown>(count)
  for (let index = 0; index < count; index++) {
    const key = keys?.[index] ?? index
    const descriptor = descriptors[key]
    const held = holdsValue(descriptor)
    flags[index] = Number(held)
    const value: unknown = held ? descriptor!.value : undefined
    values[index] = keys === undefined ? value : [key, value]
  }
  return [flags, values]
}

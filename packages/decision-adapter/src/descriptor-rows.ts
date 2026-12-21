// Capture descriptor facts in bulk without evaluating source getters.
export function descriptorRows(
  descriptors: PropertyDescriptorMap, remaining: number, length?: number,
): readonly [Uint8Array, unknown[]] {
  const keys = length === undefined ? Object.keys(descriptors) : undefined
  const count = Math.min(length ?? keys?.length ?? 0, remaining)
  const flags = new Uint8Array(count)
  const values = new Array<unknown>(count)
  for (let index = 0; index < count; index++) {
    const key = keys?.[index] ?? index
    const descriptor = descriptors[key]
    flags[index] = Number(descriptor !== undefined && 'value' in descriptor && descriptor.enumerable === true)
    const value = flags[index] === 1 ? descriptor?.value : undefined
    values[index] = keys === undefined ? value : [key, value]
  }
  return [flags, values]
}

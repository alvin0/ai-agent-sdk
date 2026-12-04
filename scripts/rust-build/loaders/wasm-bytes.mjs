const wasmBytes = '__SDK_WASM_BASE64__'
export default wasmBytes

export function decodeWasmBytes() {
  if (typeof Uint8Array.fromBase64 === 'function') return Uint8Array.fromBase64(wasmBytes)
  if (typeof atob !== 'function') return undefined
  const binary = atob(wasmBytes)
  const bytes = new Uint8Array(binary.length)
  for (let index = 0; index < binary.length; index++) bytes[index] = binary.charCodeAt(index)
  return bytes
}

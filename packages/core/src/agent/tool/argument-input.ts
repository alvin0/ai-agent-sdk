const parse = JSON.parse
const json = JSON
const number = Number
const defineProperty = Object.defineProperty
const object = Object
const array = Array
const push = Array.prototype.push
const string = String
const slice = String.prototype.slice
const charCodeAt = String.prototype.charCodeAt
const uint8Array = Uint8Array
const uint16Array = Uint16Array

const sameParser = () => JSON === json && JSON.parse === parse && Number === number && Object === object
  && Object.defineProperty === defineProperty && Array === array && Array.prototype.push === push

const sameText = () => String === string && String.prototype.slice === slice
  && String.prototype.charCodeAt === charCodeAt && Uint8Array === uint8Array && Uint16Array === uint16Array

/** Undefined requests the portable token plan. JSON cannot decode to undefined. */
export function materializeToolArgument(raw: unknown): unknown {
  if (typeof raw !== 'string' || !sameParser() || !sameText()) return undefined
  try { return parse(raw) as unknown } catch { return undefined }
}

// Runs inside QuickJS before user code. Validate before serialization can drop
// undefined fields, coerce non-finite numbers, or invoke getters/toJSON.
export const GUEST_JSON_PRELUDE = `
const __encodeArguments = (() => {
  const stringify = JSON.stringify;
  const descriptor = Object.getOwnPropertyDescriptor;
  const prototype = Object.getPrototypeOf;
  const keys = Reflect.ownKeys;
  const isArray = Array.isArray;
  const plain = Object.prototype;
  const finite = Number.isFinite, integer = Number.isSafeInteger;
  const SetType = Set, ErrorType = Error, string = String;
  const uncurry = fn => Function.prototype.call.bind(fn);
  const has = uncurry(Set.prototype.has), add = uncurry(Set.prototype.add), remove = uncurry(Set.prototype.delete);
  const own = Object.hasOwn, create = Object.create, join = uncurry(Array.prototype.join);
  return (value, maxChars = 65536, failureCode = 'PROGRAM_INVALID_ARGUMENTS') => {
    let nodes = 0;
    const seen = new SetType();
    const fail = () => { throw new ErrorType(failureCode + ': value must be bounded lossless JSON'); };
    const data = (object, key) => {
      const field = descriptor(object, key);
      if (!field || !own(field, 'value')) fail();
      return field.value;
    };
    const encode = (input, depth) => {
      if (++nodes > 32768 || depth > 64) fail();
      if (input === null || typeof input === 'boolean' || typeof input === 'string') return stringify(input);
      if (typeof input === 'number') { if (!finite(input)) fail(); return stringify(input); }
      if (typeof input !== 'object' || has(seen, input)) fail();
      add(seen, input);
      const fields = create(null);
      const names = keys(input);
      let result;
      if (isArray(input)) {
        const length = data(input, 'length');
        if (!integer(length) || length < 0 || length > 16384) fail();
        // JSON arrays cannot carry extra fields or symbol properties. Reject
        // them without reading their values (which could invoke a getter).
        if (names.length !== length + 1) fail();
        for (let i = 0; i < names.length; i++) {
          const key = names[i];
          if (key === 'length') continue;
          if (typeof key !== 'string') fail();
          const index = +key;
          if (!integer(index) || index < 0 || index >= length || string(index) !== key) fail();
        }
        fields.length = length;
        for (let index = 0; index < length; index++) fields[index] = encode(data(input, string(index)), depth + 1);
        result = '[' + join(fields, ',') + ']';
      } else {
        const proto = prototype(input);
        if (proto !== plain && proto !== null) fail();
        if (names.length > 16384) fail();
        fields.length = names.length;
        for (let index = 0; index < names.length; index++) {
          const name = names[index];
          if (typeof name !== 'string') fail();
          fields[index] = stringify(name) + ':' + encode(data(input, name), depth + 1);
        }
        result = '{' + join(fields, ',') + '}';
      }
      remove(seen, input);
      if (result.length > maxChars) {
        if (failureCode === 'NON_JSON_VALUE') {
          throw new ErrorType('PROGRAM_PROJECTION_TOO_LARGE: value exceeds its size limit');
        }
        fail();
      }
      return result;
    };
    return encode(value, 0);
  };
})();
`

// VM dump uses JSON conversion for objects. Validate in the guest before dump
// can remove undefined fields or turn NaN into null.
export function encodeGuestProjection(vm, value, maxBytes) {
  if (vm.typeof(value) === 'undefined') throw new Error('PROGRAM_NO_RESULT: End with return <json>')
  const source = `value => __encodeArguments(value, ${maxBytes}, 'NON_JSON_VALUE')`
  const serializer = vm.evalCode(source)
  if (serializer.error) { serializer.error.dispose(); throw new Error('NON_JSON_VALUE: serializer unavailable') }
  try {
    const encoded = vm.callFunction(serializer.value, vm.undefined, value)
    if (encoded.error) {
      const error = vm.dump(encoded.error)
      encoded.error.dispose()
      throw new Error(String(error?.message ?? 'NON_JSON_VALUE'))
    }
    try { return vm.getString(encoded.value) } finally { encoded.value.dispose() }
  } finally { serializer.value.dispose() }
}

export function projectionFailureCode(error) {
  const message = error instanceof Error ? error.message : ''
  if (message.startsWith('PROGRAM_NO_RESULT')) return 'PROGRAM_NO_RESULT'
  if (message.startsWith('NON_JSON_VALUE')) return 'NON_JSON_VALUE'
  if (message.startsWith('PROGRAM_PROJECTION_TOO_LARGE')) return 'PROGRAM_PROJECTION_TOO_LARGE'
  return 'PROGRAM_FAILED'
}

export function programErrorCode(error) {
  return ['PROGRAM_MODULES_UNSUPPORTED', 'PROGRAM_ASYNC_UNSUPPORTED'].includes(error?.code)
    ? error.code : 'PROGRAM_FAILED'
}

// Stop at settlement before running detached jobs. Prelude jobs retain their setup semantics.
export function settledState(vm, program, setup) {
  if (setup) {
    const jobs = vm.runtime.executePendingJobs()
    if (jobs.error) return { type: 'rejected', error: jobs.error }
    jobs.dispose()
  }
  let state = vm.getPromiseState(program)
  while (state.type === 'pending' && vm.runtime.hasPendingJob()) {
    const jobs = vm.runtime.executePendingJobs(1)
    if (jobs.error) return { type: 'rejected', error: jobs.error }
    jobs.dispose()
    state = vm.getPromiseState(program)
  }
  return state
}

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

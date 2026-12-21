import assert from 'node:assert/strict'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import { specializeImports } from './rust-build/wasm-imports.mts'

const glue = `function handleError(f, args) {
    try {
        return f.apply(this, args);
    } catch (e) {
        const idx = addToExternrefTable0(e);
        wasm.__wbindgen_exn_store(idx);
    }
}
({
        __wbg_read_key_abc: function() { return handleError(function (arg0, arg1) {
            const ret = arg0[arg1];
            return ret;
        }, arguments); },
        __wbg_call_def: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.call(arg1);
            return ret;
        }, arguments); },
})`

test('fixed arity imports preserve receivers, reentry and exception identity', () => {
  const specialized = specializeImports(glue)
  assert.doesNotMatch(specialized, /return handleError/)
  assert.equal(specializeImports(specialized), specialized)
  for (const source of [glue, specialized]) {
    const refs = []
    const errors = []
    const { __wbg_read_key_abc: read, __wbg_call_def: call } = runInNewContext(source, {
      addToExternrefTable0: value => refs.push(value) - 1,
      wasm: { __wbindgen_exn_store: index => errors.push(refs[index]) },
    })
    let reads = 0
    const receiver = { get value() { reads++; return call(function () { return this }, this) } }
    assert.equal(read(receiver, 'value'), receiver)
    assert.equal(reads, 1)
    assert.equal(read(receiver, 'missing'), undefined)
    assert.equal(errors.length, 0)
    for (const value of [{}, undefined, Symbol(), 42]) {
      assert.equal(read({ get key() { throw value } }, 'key'), undefined)
      assert.equal(call(() => { throw value }, receiver), undefined)
      assert.equal(errors.length, 2)
      assert.equal(errors.shift(), value)
      assert.equal(errors.shift(), value)
    }
  }
})

test('unrecognized handlers and context-sensitive bodies are left alone', () => {
  for (const input of [
    glue.replace('f.apply', 'f.safeApply'),
    glue.replaceAll('const ret', 'const context = arguments; const ret'),
    glue.replaceAll('const ret', 'const context = this; const ret'),
    glue.replaceAll('function()', 'function(arg)'),
  ]) assert.equal(specializeImports(input), input)
})

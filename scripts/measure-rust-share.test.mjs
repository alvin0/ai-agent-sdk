import assert from 'node:assert/strict'
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import test from 'node:test'
import { countLines, measure } from './measure-rust-share.mjs'

test('counts JavaScript and TypeScript code around line and block comments', () => {
  const source = [
    '',
    '// line comment',
    '/** documentation',
    ' * continued',
    ' */ const first = 1; // trailing',
    '/* left */ const second = 2; /* right */',
    '/* beginning',
    'end */',
    'const third = "https://example.com/*text*/";',
    'const fourth = /[/*]/; // trailing',
    'const fifth = `// template text',
    '${',
    '  /* template expression comment */',
    '  first',
    '}`;',
  ].join('\r\n') + '\r\n'
  assert.deepEqual(countLines(source, 'js').source, { raw: 15, code: 8 })
})

test('counts Rust docs, nested comments, and code after multiline literals', () => {
  const source = [
    '//! crate docs',
    '/// item docs',
    '/* outer /* nested */',
    'still a comment */ fn keep() {}',
    'let text = r#"/* string',
    '// still in the string "#;',
    "let closing_brace = '}'; // character",
    "fn borrow<'a>(s: &'a str) -> &'a str { s }",
  ].join('\n')
  assert.deepEqual(countLines(source, 'rust').source, { raw: 8, code: 5 })
})

test('separates test modules and keeps production code on a shared line', () => {
  const source = [
    'fn production() {}',
    '#[cfg(test)] // test only',
    '#[allow(dead_code)]',
    'mod tests {',
    '',
    '    // comment',
    '    const S: &str = r#"}"#;',
    '    mod inner { /* } */ }',
    '}',
    '#[cfg(test)] mod test_helper;',
    '#[cfg(test)] mod shared {} fn retained() {}',
    '#[cfg(test)] mod first {} #[cfg(test)] mod second {}',
  ].join('\n')
  assert.deepEqual(countLines(source, 'rust'), {
    source: { raw: 2, code: 2 }, tests: { raw: 10, code: 8 },
    externalModules: ['test_helper'],
  })
})

test('reports integration tests, declarations and generated files apart from source', t => {
  const root = mkdtempSync(join(tmpdir(), 'measure-rust-share-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const fixtures = {
    'rust/core/src/lib.rs': 'pub fn production() {}\n#[cfg(test)] mod fixtures;\n',
    'rust/core/src/fixtures.rs': 'fn helper() {}\n',
    'rust/core/tests/works.rs': '// integration test\n#[test] fn works() {}\n',
    'packages/core/src/index.cts': '// comment\nexport const enabled = true\n',
    'packages/core/src/api.d.ts': 'export declare function f(): void\n',
    'packages/core/src/api.d.mts': 'export declare function g(): void\n',
    'packages/core/src/mixed.ts': [
      'export const begin = 1',
      '// BEGIN @generated public types',
      'export type Type = string',
      '// END @generated public types',
      'export const end = 2',
      '',
    ].join('\r\n'),
    'packages/core/src/generated.js': '// @generated\nexport const value = 3\n',
    'packages/core/dist/result.js': 'export const out = 4\n',
  }
  for (const [name, source] of Object.entries(fixtures)) {
    const path = join(root, name)
    mkdirSync(dirname(path), { recursive: true })
    writeFileSync(path, source)
  }
  const files = {}
  const { totals, excludedGenerated, excludedGeneratedSections, rustSharePercent } = measure(root, {
    onHandwritten(file, lines) { files[file] = lines },
  })
  assert.deepEqual(files, { 'packages/core/src/index.cts': 1, 'packages/core/src/mixed.ts': 2 })
  assert.deepEqual(totals, {
    rust: { raw: 1, code: 1 }, rustTest: { raw: 4, code: 3 },
    ts: { raw: 4, code: 3 }, declarations: { raw: 2, code: 2 },
  })
  assert.deepEqual(excludedGenerated, ['packages/core/src/generated.js'])
  assert.deepEqual(excludedGeneratedSections, ['packages/core/src/mixed.ts'])
  assert.equal(rustSharePercent, 25)
})

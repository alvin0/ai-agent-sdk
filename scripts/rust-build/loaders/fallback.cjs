// The package directory is available here even after Babel transforms the ESM loader.
// A pure ESM runner can evaluate the shim without CommonJS globals.
if (typeof module !== 'undefined') {
  module.exports = {
    filename: typeof __filename === 'string' ? __filename : undefined,
    embedded: () => require('./embedded.cjs'),
  }
}

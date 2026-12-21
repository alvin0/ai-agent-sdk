// Bundlers can follow this literal dependency while Node loads it on demand.
// ESM-only module runners may evaluate this shim without CommonJS globals.
if (typeof module !== 'undefined') module.exports = () => require('../dist-web/web-sync.js')

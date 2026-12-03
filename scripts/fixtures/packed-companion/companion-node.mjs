import { runCompanionEvidence } from './companion-evidence.mjs'

console.log(JSON.stringify(await runCompanionEvidence(process.argv[2])))

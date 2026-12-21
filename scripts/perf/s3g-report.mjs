// Compare the two independent count runs.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
const [prior,current] = process.argv.slice(2)
function read(dir,lane) {
  return readFileSync(dir+'/'+lane+'.jsonl','utf8').trim().split('\n').map(line=>JSON.parse(line))
}
function median(rows,key) {
  assert.equal(rows.length,5)
  return rows.map(row=>row[key]).sort((a,b)=>a-b)[2]
}
for (const lane of ['native','wasm']) {
  const baseline=read(prior,lane)
  const candidate=read(current,lane)
  assert.equal(baseline.length,5)
  assert.equal(candidate.length,5)
  for(const [index,{name,rows}] of baseline.entries()){
    const other=candidate[index]
    assert.equal(name,other.name)
    assert.equal(new Set([...rows,...other.rows].map(row=>row.digest)).size,1)
    const [a,b]=[rows,other.rows].map(r=>median(r,'calls'))
    const entries=[rows,other.rows].map(r=>median(r,'named'))
    const added=b-a
    console.log('|',lane,'|',name,'|',entries.join(' → '),'|',a,'→',b,'|',added,'|')
    for (const batch of [rows,other.rows]) for (const key of ['named','calls']) {
      const values=batch.map(row=>row[key])
      if(new Set(values).size>1) console.error(lane,name,key,values)
    }
  }
}

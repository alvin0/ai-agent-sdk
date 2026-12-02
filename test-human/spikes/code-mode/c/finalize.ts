import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'
import {basename,dirname,resolve} from 'node:path'
import {existsSync,readFileSync,readdirSync,writeFileSync} from 'node:fs'
import {report} from './report.ts'
import {rng} from './fixture.ts'

const dir=resolve(process.argv[2]??'')
assert.equal(dirname(dir),resolve('artifacts/spikes'))
assert.match(basename(dir),/^code-mode-c-[\dTZ-]+$/)
const text=name=>readFileSync(dir+'/'+name,'utf8')
const save=(name,value)=>writeFileSync(dir+'/'+name,value)
const json=(name,value)=>save(name,JSON.stringify(value,null,2)+'\n')
const hash=data=>createHash('sha256').update(data).digest('hex')
const lines=name=>text(name).trim().split('\n').filter(Boolean).map(line=>JSON.parse(line))
const manifest=JSON.parse(text('manifest.json')),summary=JSON.parse(text('summary.json'))
assert.equal(hash(text('fixture.json')),manifest.fixtureSha256)
const legacy=existsSync(dir+'/captured-run.ts')
if(legacy){
  for(const file of ['run.ts','report.ts','fixture.ts']){
    assert.equal(manifest.harnessSha256['test-human/spikes/code-mode/c/'+file],hash(text('captured-'+file)))
  }
  if(!existsSync(dir+'/runs.captured.jsonl'))save('runs.captured.jsonl',text('runs.jsonl'))
}
const rows=lines(legacy?'runs.captured.jsonl':'runs.jsonl')
const scripts=lines('scripted.jsonl')
const {tasks,arms}=manifest
const pilot=rows.filter(r=>r.phase==='pilot')
const live=rows.filter(r=>r.phase==='development'&&r.status!=='infra-failed')
const sum=(xs,k)=>xs.reduce((a,r)=>a+(r[k]??0),0)
assert.equal(summary.spent,sum(rows,'totalTokens'))
assert.ok(summary.spent<=manifest.ceiling)
assert.equal(scripts.length,24)
assert.ok(scripts.every(r=>r.status==='pass'))
const schemaCount={OFF:48,BOTH:49,'CODE-ONLY':1}
for(const r of rows.filter(r=>r.status!=='infra-failed')){
  assert.equal(r.wireSchemaCounts.length,r.modelRounds)
  assert.ok(r.wireSchemaCounts.every(n=>n===schemaCount[r.arm]))
  const expected=tasks.find(t=>t.id===r.task)?.expected
  if(r.status==='pass')assert.deepEqual(JSON.parse(r.answer),expected)
}
if(summary.stopReason==='completed'&&manifest.live){
  assert.equal(pilot.filter(r=>r.status!=='infra-failed').length,3)
  assert.deepEqual(live.map(({task,arm,repeat})=>({task,arm,repeat})),manifest.schedule)
}
let firstRoundBounds
if(legacy){
  // In a first request the tool schema depends only on the arm and the user
  // message only on the task. They occupy separate message/definition slots.
  // Intersection across equal arms and tasks tightens bounds without assigning
  // cache tokens to individual rounds or assuming a cache block size.
  const names=[...arms,...tasks.map(t=>t.id)]
  const distance=names.map((_,i)=>names.map((_,j)=>i===j?0:Infinity))
  const bounds=(a,b)=>[-distance[names.indexOf(a)][names.indexOf(b)],distance[names.indexOf(b)][names.indexOf(a)]]
  for(const r of rows.filter(r=>r.status!=='infra-failed'&&r.modelRounds>0)){
    const a=names.indexOf(r.arm),t=names.indexOf(r.task)
    const input=r.totalTokens-r.outputTokens
    const cache=input-r.inputTokens
    const lower=r.firstRoundInputTokens,upper=Math.min(lower+cache,Math.floor(input/r.modelRounds))
    distance[t][a]=Math.min(distance[t][a],upper)
    distance[a][t]=Math.min(distance[a][t],-lower)
  }
  for(let k=0;k<names.length;k++)for(let i=0;i<names.length;i++)for(let j=0;j<names.length;j++)
    distance[i][j]=Math.min(distance[i][j],distance[i][k]+distance[k][j])
  assert.ok(distance.every((d,i)=>d[i]===0),'Inconsistent additive prompt bounds')
  firstRoundBounds={method:'First input = arm schema component + task prompt component. Request histories append, so first input <= average full input over rounds. Intersect exact zero-cache records and all per-run bounds; no cache-block assumption.',
    schemaDifferenceFromOff:Object.fromEntries(arms.map(a=>[a,bounds(a,'OFF')])),
    byTask:Object.fromEntries(tasks.map(t=>[t.id,Object.fromEntries(arms.map(a=>[a,bounds(a,t.id)]))]))}
  // Separately fit the cache granularity empirically; never label a fitted
  // integer as a provider-reported input count.
  const observed=rows.filter(r=>r.status!=='infra-failed'&&r.modelRounds>0)
  const gcd=(a,b)=>b===0?a:gcd(b,a%b)
  const quantum=observed.reduce((g,r)=>gcd(g,r.totalTokens-r.inputTokens-r.outputTokens),0)
  if(quantum===128){
    let changed=true
    while(changed){
      changed=false
      for(const r of observed){
        const [lo,hi]=bounds(r.arm,r.task)
        const base=r.firstRoundInputTokens
        const lower=base+quantum*Math.ceil((lo-base)/quantum)
        const upper=base+quantum*Math.floor((hi-base)/quantum)
        assert.ok(lower<=upper,'Cache-block fit inconsistent')
        const a=names.indexOf(r.arm),t=names.indexOf(r.task)
        if(lower>lo||upper<hi)changed=true
        distance[a][t]=-lower
        distance[t][a]=upper
      }
      for(let k=0;k<names.length;k++)for(let i=0;i<names.length;i++)for(let j=0;j<names.length;j++)
        distance[i][j]=Math.min(distance[i][j],distance[i][k]+distance[k][j])
      assert.ok(distance.every((d,i)=>d[i]===0))
    }
    firstRoundBounds.cacheFit={assumption:'Per-round cached input is a multiple of the observed aggregate GCD. Independent of conservative bounds; not a provider counter.',quantum,
      byTask:Object.fromEntries(tasks.map(t=>[t.id,Object.fromEntries(arms.map(a=>[a,bounds(a,t.id)]))]))}
  }
  json('first-round-bounds.json',firstRoundBounds)
}
if(legacy){
  // Preserve the SDK counter exactly. Responses subtracts cache reads/writes
  // from inputTokens; reconstruct only the combined cache bucket from totals.
  for(const r of rows) {
    r.firstRoundAccounting='legacy'
    r.firstRoundUncachedInputTokens=r.firstRoundInputTokens
    r.cacheAccounting='input plus output subtracted from total; cache reads and writes combined'
    r.cachedInputTokens=r.totalTokens==null||r.inputTokens==null||r.outputTokens==null?null:r.totalTokens-r.inputTokens-r.outputTokens
    assert.ok(r.cachedInputTokens==null||r.cachedInputTokens>=0)
    const bound=firstRoundBounds.byTask[r.task][r.arm]
    r.firstRoundTotalBounds=bound
    const fit=firstRoundBounds.cacheFit?.byTask[r.task][r.arm]
    r.firstRoundEstimatedTotalInputTokens=fit&&fit[0]===fit[1]?fit[0]:null
    r.firstRoundTotalInputTokens=r.cachedInputTokens===0?r.firstRoundInputTokens:bound[0]===bound[1]?bound[0]:null
  }
  save('runs.jsonl',rows.map(r=>JSON.stringify(r)+'\n').join(''))
}
let markdown=report([...scripts,...rows],summary.stopReason,dir)
if(legacy){
  const matched=pilot.filter(r=>r.totalTokens!=null&&r.modelRounds>0)
  const upper=r=>Math.floor((r.totalTokens-r.outputTokens)/r.modelRounds)
  const ranges=matched.map(r=>r.arm+' '+r.firstRoundUncachedInputTokens+'–'+upper(r)).join(', ')
  markdown=markdown.replace('Vì vậy chênh lệch', 'Cận dưới–trên trên M1: '+ranges+'. Vì vậy chênh lệch')
  markdown=markdown.replace('Input vòng 1 toàn phần ở development', 'cachedInputTokens trong runs.jsonl là tổng phần cache suy ra từ total − output − input chưa cache. SDK tách cache read/write ở packages/protocol-responses/src/stream-usage.ts:22. Bản thu gốc không lưu riêng hai bucket. Input vòng 1 toàn phần ở development')
  if(firstRoundBounds.cacheFit&&live.length===48){
    const estimates=arms.map(a=>live.filter(r=>r.arm===a).map(r=>r.firstRoundEstimatedTotalInputTokens).sort((a,b)=>a-b))
    if(estimates.every(xs=>xs.every(Number.isFinite))){
      const med=xs=>(xs[xs.length>>1]+xs[(xs.length-1)>>1])/2
      markdown=markdown.replace('**Độ trễ ', 'Nếu áp dụng bước cache 128 token khớp toàn bộ counter gộp, hệ cận cho đúng một nghiệm trên mỗi lượt. Ước tính median tổng input vòng 1 ở development (OFF / BOTH / CODE-ONLY) là '+estimates.map(med).join(' / ')+' token. Đây là phép khôi phục có giả định; file raw vẫn giữ counter vòng 1 SDK báo.\n\n**Độ trễ ')
    }
  }
  const offsets=firstRoundBounds.schemaDifferenceFromOff
  markdown=markdown.replace('**Độ trễ ', 'Đối soát cả 8 prompt, với schema theo arm và prompt theo task ở hai phần riêng, cho chênh lệch tổng input so với OFF: BOTH '+offsets.BOTH.join(' đến ')+' token; CODE-ONLY '+offsets['CODE-ONLY'].join(' đến ')+' token. Đây là khoảng khả dĩ theo counter và lịch sử chỉ nối thêm. [Cận theo từng task và arm](first-round-bounds.json).\n\n**Độ trễ ')
  markdown=markdown.replace('[live](runs.jsonl)', '[live có đối soát](runs.jsonl), [live nguyên gốc](runs.captured.jsonl)')
}
if(live.length===48){
  const paired=(a,b,category)=>live.filter(r=>r.arm===a&&(!category||r.category===category)).map(r=>[r,live.find(x=>x.task===r.task&&x.repeat===r.repeat&&x.arm===b)])
  const random=rng(manifest.seed)
  const median=xs=>{const s=[...xs].sort((a,b)=>a-b);return (s[s.length>>1]+s[(s.length-1)>>1])/2}
  function interval(pairs,metric){
    const samples=[]
    for(let i=0;i<5000;i++){
      const draw=pairs.map(()=>pairs[Math.floor(random()*pairs.length)])
      const value=metric(draw.map(p=>p[0]),draw.map(p=>p[1]))
      if(Number.isFinite(value))samples.push(value)
    }
    samples.sort((a,b)=>a-b)
    return [samples[Math.floor(samples.length*.025)],samples[Math.floor(samples.length*.975)]].map(x=>Math.round(x*10)/10)
  }
  const perPass=xs=>sum(xs,'totalTokens')/xs.filter(r=>r.status==='pass').length
  const delta=(x,y)=>100*(x/y-1)
  const pairedCI={
    method:'5000 bootstrap resamples of task x repeat pairs, percentile CI (percent changes), conditional on fixture',
    codeOnlyVsBothTokensPerPass:interval(paired('CODE-ONLY','BOTH'),(a,b)=>delta(perPass(a),perPass(b))),
    codeOnlyVsOffTokensPerPass:interval(paired('CODE-ONLY','OFF'),(a,b)=>delta(perPass(a),perPass(b))),
    bothVsOffLatencyWall:interval(paired('BOTH','OFF','latency'),(a,b)=>delta(median(a.map(r=>r.wallMs)),median(b.map(r=>r.wallMs)))),
  }
  json('paired-intervals.json',pairedCI)
  markdown=markdown.replace('**Kiểm tra đối chứng', 'Bootstrap ghép cặp 95% cho chênh lệch token/task đúng của CODE-ONLY so với BOTH là '+pairedCI.codeOnlyVsBothTokensPerPass.join(' đến ')+'%, so với OFF là '+pairedCI.codeOnlyVsOffTokensPerPass.join(' đến ')+'%. Khoảng cho wall p50 BOTH so với OFF ở bốn cặp latency là '+pairedCI.bothVsOffLatencyWall.join(' đến ')+'%. [Số liệu bootstrap](paired-intervals.json).\n\n**Kiểm tra đối chứng')
}
if(existsSync(dir+'/visibility.json')){
  const v=JSON.parse(text('visibility.json'))
  assert.equal(v.forgedRootsDenied,1)
  assert.equal(v.hiddenRootExecutions,0)
  assert.equal(v.admittedChildren,1)
  markdown=markdown.replace('Cách mô phỏng này phụ thuộc transport Codex.', 'Cách mô phỏng này phụ thuộc transport Codex. Thử gọi cùng một tool ẩn từ root và qua guest: interceptor từ chối root, child thực thi đúng một lần. Cả sáu list tool trả đủ 24 ID duy nhất khi phân trang. [Đối chứng quyền gọi](visibility.json).')
}
save('REPORT.md',markdown)
save('analysis-finalize.ts',readFileSync(new URL('./finalize.ts',import.meta.url)))
save('analysis-report.ts',readFileSync(new URL('./report.ts',import.meta.url)))
json('SHA256SUMS.json',Object.fromEntries(readdirSync(dir).filter(n=>n!=='SHA256SUMS.json').sort().map(n=>[n,hash(readFileSync(dir+'/'+n))])))
console.log(dir,live.length,summary)

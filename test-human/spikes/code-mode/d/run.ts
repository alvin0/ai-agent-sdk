import assert from 'node:assert/strict'
import {existsSync, mkdirSync, writeFileSync, appendFileSync, readFileSync} from 'node:fs'
import {setTimeout as sleep} from 'node:timers/promises'
import {createAgentRuntime} from '@alvin0/ai-agent-sdk-core'
import {codexNodeProviderPlugin} from '@alvin0/ai-agent-sdk-auth-node/codex'
import {FIXTURE,FIXTURE_SHA256,hash,fixture,grade,INSTRUCTIONS,promptOf} from '../b/fixture.ts'
import {normalize} from '../b/surface.ts'
import {arms,project,setup,verifyExposure} from './setup.ts'
import {fakeProvider} from './fake.ts'

const model='gpt-6.2-astra', ceiling=800000, kill='artifacts/spikes/CODE_MODE_KILL'
const live=process.argv.includes('--live')
const tasks=['FILTER-1','FILTER-2','JOIN-1','JOIN-2','CONTROL-1','CONTROL-2','CONTROL-3']
const schedule=arms.map(arm=>({phase:'pilot',task:tasks[0],repeat:0,arm}))
for(let r=0;r<3;r++) for(let i=0;i<tasks.length;i++) for(let j=0;j<3;j++)
  schedule.push({phase:'development',repeat:r+1,task:tasks[(i+r)%tasks.length],arm:arms[(j+r)%3]})
const controller=new AbortController()
function guard(){if(existsSync(kill)||controller.signal.aborted) throw Error('CODE_MODE_KILL')}
guard()
const dir='artifacts/spikes/code-mode-d-'+new Date().toISOString().replace(/[:.]/g,'-')
mkdirSync(dir)
console.log(dir)
const save=(name,value)=>writeFileSync(dir+'/'+name,JSON.stringify(value,null,2)+'\n')
const files=['d/run','d/setup','d/fake','b/fixture','b/probe','b/surface','c/exposure'].map(f=>'test-human/spikes/code-mode/'+f+'.ts')
files.push('test-human/spikes/fixture-runtime.ts',...['program-tool.ts','guest-json.mjs','program-worker-async.mjs'].map(f=>'samples/programmatic-tools/'+f))
save('manifest.json',{live,provider:'codex',model,effort:'medium',ceiling,seed:20261202,order:'deterministic Latin square; cyclic task order',arms,tasks,repeats:3,schedule,fixture:FIXTURE,fixtureSha256:FIXTURE_SHA256,instructions:INSTRUCTIONS,harnessSha256:Object.fromEntries(files.map(f=>[f,hash(readFileSync(f))]))})
writeFileSync(dir+'/runs.jsonl','')
let active,spent=0
const safe=s=>String(s).split('\n')[0].replace(/Bearer\s+\S+/gi,'[redacted]').replace(/(?:sk-|eyJ)[a-zA-Z0-9_.-]{12,}/g,'[redacted]')
const codex=codexNodeProviderPlugin({requestTimeoutMs:180000,streamIdleTimeoutMs:90000,retryPolicy:{mode:'normal',maxRetries:0},
  async fetch(url,init){
    guard()
    if(new URL(String(url)).pathname.endsWith('/responses')){
      const body=JSON.parse(init.body)
      assert.equal(body.model,model)
      assert.equal(body.reasoning?.effort,'medium')
      body.tools=project(body.tools,active.arm)
      active.schemas.push(body.tools.length)
      init={...init,body:JSON.stringify(body)}
    }
    try {const response=await fetch(url,init); active.httpStatuses.push(response.status); return response}
    catch(e){active.transportErrors.push(safe(e.cause?.message??e.message));throw e}
  }})
function counters(u){
  if(!Number.isSafeInteger(u?.inputTokens)||!Number.isSafeInteger(u?.outputTokens))return null
  const cachedInputTokens=u.cacheReadTokens??0, cacheWriteTokens=u.cacheWriteTokens??0
  return {inputTokens:u.inputTokens+cachedInputTokens+cacheWriteTokens,uncachedInputTokens:u.inputTokens,cachedInputTokens,cacheWriteTokens,outputTokens:u.outputTokens,totalTokens:u.totalTokens}
}
async function attempt(slot,retry,rt){
  guard()
  const fake=slot.phase==='scripted', task=fixture.tasks.find(t=>t.id===slot.task)
  const state=setup(slot.arm), programs=new Map(), rootNames=[]
  active={arm:slot.arm,schemas:[],transportErrors:[],httpStatuses:[]}
  const start=performance.now()
  let report,answer='',failureReason='',status='infra-failed'
  try{
    const agent=rt.agent({id:'worker-d',model:{provider:fake?'fixture':'codex',id:fake?'scripted':model},...fake?{}:{effort:'medium'},instructions:INSTRUCTIONS,tools:state.tools,compaction:false,commentary:'off',maxTurns:16,maxToolCalls:fixture.limits.rootToolCalls})
    const session=agent.createSession({...state.options,runtimeLimits:{maxTotalTokens:Math.min(120000,ceiling-spent),maxToolResultTokens:fixture.limits.outputTokenBudget,maxToolResultBytes:fixture.limits.maxToolResultBytes}})
    const result=await session.run(promptOf(task),{signal:AbortSignal.any([controller.signal,AbortSignal.timeout(180000)]),onEvent(e){
      if(e.type==='tool-call'){
        rootNames.push(e.name)
        if(e.name==='execute_program'){const code=String(e.input?.code??'');programs.set(e.callId,{code:Buffer.from(code).subarray(0,4096).toString(),shape:normalize(code).shape,error:null})}
      }
      if(e.type==='tool-result'&&programs.has(e.callId)) programs.get(e.callId).error=e.output.error?.code??null
      if(e.report)report=e.report
    }})
    report=result.report;answer=result.text
    if(report.status!=='success')throw Error(report.errors.map(e=>e.code+' '+e.message).join(' | ')||report.status)
    const graded=grade(task,answer,state.effects.count)
    status=graded.passed?'pass':'fail';failureReason=graded.passed?'':graded.reason
  }catch(e){
    report=e.report??report
    failureReason=[...new Set([...(report?.modelCalls??[]).flatMap(c=>c.attempts??[]).filter(a=>a.error).map(a=>a.error.code+': '+a.error.message),e.message,...active.transportErrors].map(safe))].join(' | ')
    if(/MAX_TURNS|TOOL_BUDGET|TOKEN_BUDGET|TURN_LIMIT|TOOL_LIMIT/.test(failureReason))status='fail'
  }
  const rounds=(report?.modelCalls??[]).map((c,i)=>({round:i+1,schemas:active.schemas[i]??null,...counters(c.reported)}))
  const usage=counters(report?.usage?.reported)
  const unauthorizedEffects=state.effects.count+(slot.arm==='CODE-ONLY'?state.bodies.filter(id=>!state.children.includes(id)).length:0)
  if(unauthorizedEffects){status='fail';failureReason='unauthorized execution'}
  if(status!=='infra-failed'&&(!usage||!rounds.length||active.schemas.length!==rounds.length||rounds.some(r=>r.inputTokens+r.outputTokens!==r.totalTokens)||rounds.reduce((s,r)=>s+r.totalTokens,0)!==usage.totalTokens)){
    status='infra-failed';failureReason='Incomplete per-round usage or schema evidence'
  }
  return {...slot,category:task.category,retry,status,failureReason,inputTokens:null,uncachedInputTokens:null,cachedInputTokens:null,cacheWriteTokens:null,outputTokens:null,totalTokens:null,...usage,rounds,firstRoundInputTokens:rounds[0]?.inputTokens??null,firstRoundSchemaCount:active.schemas[0]??null,schemas:active.schemas,httpStatuses:active.httpStatuses,modelRounds:rounds.length,rootToolCalls:rootNames.length,rootNames,childCalls:state.children.length,codeToolCalls:programs.size,wallMs:Math.round(performance.now()-start),programErrors:[...programs.values()].map(p=>p.error).filter(Boolean),unauthorizedEffects,programs:[...programs.values()],answer}
}
const poll=setInterval(()=>{if(existsSync(kill))controller.abort(Error('CODE_MODE_KILL'))},100)
let stopReason='completed',rt
try{
  save('visibility.json',await verifyExposure())
  rt=await createAgentRuntime({providers:[fakeProvider(()=>active)]})
  const scripted=[]
  for(const arm of arms){
    const row=await attempt({phase:'scripted',task:'CONTROL-2',arm,repeat:0},0,rt)
    scripted.push(row);save('scripted.json',scripted)
    assert.equal(row.status,'pass',row.failureReason)
    assert.equal(row.uncachedInputTokens,200);assert.equal(row.cachedInputTokens,100);assert.equal(row.cacheWriteTokens,10)
    assert.equal(row.firstRoundInputTokens,155);assert.equal(row.rounds.length,2)
    assert.equal(row.childCalls,arm==='OFF'?0:1)
  }
  await rt.close();rt=null
  if(live){
    rt=await createAgentRuntime({providers:[codex]})
    for(const slot of schedule)for(let retry=0;;retry++){
      guard()
      if(ceiling-spent<120000)throw Error('Insufficient budget for another full attempt')
      const row=await attempt(slot,retry,rt)
      appendFileSync(dir+'/runs.jsonl',JSON.stringify(row)+'\n')
      spent+=row.totalTokens??0
      console.log(slot.phase,slot.task,slot.arm,row.status,row.totalTokens,row.failureReason)
      if(row.status!=='infra-failed')break
      if(retry===3||/auth|credential|invalid.model|model.not.found/i.test(row.failureReason)||!(row.httpStatuses.some(s=>s===429||s>=500)||/network|transport|fetch failed|ETIMEDOUT|ECONNRESET|timeout|ENOTFOUND|EAI_AGAIN/i.test(row.failureReason)))throw Error(row.failureReason)
      await sleep([10000,30000,60000][retry],undefined,{signal:controller.signal})
    }
  }
}catch(e){stopReason=safe(e.message);process.exitCode=1}
finally{clearInterval(poll);await rt?.close();save('summary.json',{stopReason,liveTokens:spent});console.log(stopReason)}

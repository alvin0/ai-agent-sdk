import {createHash,randomUUID} from 'node:crypto'
import {readFileSync,writeFileSync,appendFileSync,mkdirSync,existsSync} from 'node:fs'
import {isDeepStrictEqual} from 'node:util'
import {setTimeout as sleep} from 'node:timers/promises'
import {createAgentRuntime,ModelAdapter,ToolCallId} from '@alvin0/ai-agent-sdk-core'
import {defineTool} from '@alvin0/ai-agent-sdk-core/agent'
import {defineModelProviderPlugin} from '@alvin0/ai-agent-sdk-core/provider'
import {codexNodeProviderPlugin} from '@alvin0/ai-agent-sdk-auth-node/codex'
import {createProgramTool,RESEARCH_QUICKJS_ENTRY} from '../../../../samples/programmatic-tools/program-tool.ts'
import {catalog,declarations,fixture,read,rng,seed,tasks} from './fixture.ts'
import {report} from './report.ts'
import {project,hiddenRoot} from './exposure.ts'

const kill='artifacts/spikes/CODE_MODE_KILL'
const live=process.argv.includes('--live')
const arms=['OFF','BOTH','CODE-ONLY']
const model='gpt-6.2-astra', ceiling=2_000_000
const dir='artifacts/spikes/code-mode-c-'+new Date().toISOString().replace(/[:.]/g,'-')
mkdirSync(dir)
console.log(dir)
const save=(name,data)=>writeFileSync(dir+'/'+name,data)
const json=(name,data)=>save(name,JSON.stringify(data,null,2)+'\n')
const hash=data=>createHash('sha256').update(data).digest('hex')
json('fixture.json',fixture)
const random=rng(seed)
const schedule=[1,2].flatMap(repeat=>tasks.flatMap(task=>arms.map(arm=>({task:task.id,arm,repeat}))))
for(let i=schedule.length-1;i>0;i--){const j=Math.floor(random()*(i+1)); [schedule[i],schedule[j]]=[schedule[j],schedule[i]]}
const pilot=arms.map(arm=>({task:'M1',arm,repeat:0}))
const files=['fixture.ts','report.ts','run.ts','exposure.ts'].map(n=>'test-human/spikes/code-mode/c/'+n).concat(['program-tool.ts','program-worker-async.mjs','guest-json.mjs'].map(n=>'samples/programmatic-tools/'+n))
json('manifest.json',{model,effort:'medium',provider:'codex',live,seed,arms,tasks:fixture.tasks,repeats:2,ceiling,pilot,schedule,
  fixtureSha256:hash(readFileSync(dir+'/fixture.json')),harnessSha256:Object.fromEntries(files.map(n=>[n,hash(readFileSync(n))])),
  gates:{C1:'CODE-ONLY tokens/pass 30% below BOTH, quality noninferior within 5pp and compare OFF',C2:'BOTH latency p50 >130% OFF attributable to sequential children'},delayMs:300})
const records=[]
let spent=0,stopReason='completed',active
const killSwitch=new AbortController()
const poll=setInterval(()=>{if(existsSync(kill))killSwitch.abort(Error('CODE_MODE_KILL'))},100)
const guard=()=>{if(existsSync(kill)||killSwitch.signal.aborted)throw Error('CODE_MODE_KILL')}
const codex=codexNodeProviderPlugin({requestTimeoutMs:180000,streamIdleTimeoutMs:90000,
  async fetch(url,init){
    guard()
    if(new URL(String(url)).pathname.endsWith('/responses')){
      const body=JSON.parse(init.body)
      if(body.model!==model||body.reasoning?.effort!=='medium')throw Error('Unexpected wire model or effort')
      body.tools=project(body.tools,active.arm)
      active.schemas.push(body.tools.length)
      init={...init,body:JSON.stringify(body)}
    }
    return fetch(url,init)
  }})
const instructions='Use the operations directory to answer from current records. Return only the requested JSON.'
const codeName='execute_program'
function scripted(state,task,arm){
  const values=[], planned=[]
  let round=0
  class Script extends ModelAdapter {
    async resolveModel(provider,id){return {provider,id,name:id,context:{contextWindow:200000}}}
    async *stream(request){
      state.schemas.push(project(request.tools,arm).length)
      if(round>0){
        const last=planned.at(-1)
        if(arm==='OFF')values.push(last.map(([name,args])=>state.values.get(name+JSON.stringify(args))))
        else values.push(state.lastProgram)
      }
      const step=task.steps[round++]
      if(step){
        const batch=step(values)
        planned.push(batch)
        const calls=arm==='OFF'?batch:[[codeName,{code:'return await Promise.all(['+batch.map(([name,args])=>'tools.'+name+'('+JSON.stringify(args)+')').join(',')+']);'}]]
        for(const [index,[name,args]] of calls.entries())yield {type:'block-end',index,block:{type:'tool-call',id:ToolCallId(randomUUID()),name,arguments:JSON.stringify(args)}}
        yield {type:'finish',reason:{kind:'tool-calls'}}
      }else{
        yield {type:'block-end',index:0,block:{type:'text',text:JSON.stringify(task.projection(values))}}
        yield {type:'finish',reason:{kind:'stop'}}
      }
    }
  }
  return defineModelProviderPlugin({id:'fixture',routes:['fixture'],displayName:'Scripted C',setup(r){r.registerAdapter(new Script())}})
}
const truncate=s=>Buffer.from(s).subarray(0,4096).toString('utf8').replace(/\uFFFD$/,'')
function errorLine(error){
  const cause=error?.cause
  const lines=[error?.message,cause?.message,cause?.cause?.message].filter(Boolean)
  return [...new Set(lines)].join(' | ').replace(/Bearer\s+\S+/gi,'[redacted]').split('\n')[0]
}
async function attempt(item,phase,runtime,retry){
  guard()
  const {arm,repeat}=item,task=tasks.find(t=>t.id===item.task),fake=phase==='scripted'
  const state={arm,schemas:[],values:new Map(),lastProgram:null}
  active=state
  const intervals=[],codes=[],errors=[],rootNames=[],childNames=[]
  let hiddenBodies=0
  const permittedBodies=new Set()
  const tools=catalog.map(s=>defineTool({name:s.name,description:s.description,parameters:s.parameters,experimentalOutputSchema:s.output,
    isConcurrencySafe:()=>true,async execute(args,ctx){
      if(arm==='CODE-ONLY'&&!permittedBodies.has(ctx.callId))hiddenBodies++
      if(s.name==='deployments_status'){
        const start=performance.now()
        await sleep(300,undefined,{signal:ctx.signal})
        intervals.push([start,performance.now()])
      }
      const value=read(s.name,args)
      if(fake)state.values.set(s.name+JSON.stringify(args),value)
      return value
    }}))
  if(arm!=='OFF'){
    const base=createProgramTool({executor:'async',quickjsEntry:RESEARCH_QUICKJS_ENTRY})
    tools.push({...base,description:'Run an async JavaScript function body. Await tools and return JSON. Child calls are sequential even in Promise.all.\n'+declarations,
      async execute({code},ctx){
        const reply=await base.execute({code:'const tools = Object.fromEntries(TOOLS.map(({name}) => [name, args => callTool(name,args)]));\n'+code},ctx)
        if(fake)state.lastProgram=reply.result
        return reply
      }})
  }
  const rt=runtime??await createAgentRuntime({providers:[scripted(state,task,arm)]})
  let report,answer='',failure='',status='infra-failed'
  const started=performance.now()
  try {
    const agent=rt.agent({id:'ops',model:{provider:fake?'fixture':'codex',id:fake?'scripted':model},...fake?{}:{effort:'medium'},instructions,tools,compaction:false,commentary:'off',maxTurns:14,maxToolCalls:60})
    const session=agent.createSession({conversationId:randomUUID(),...fake?{}:{runtimeLimits:{maxTotalTokens:Math.min(200000,ceiling-spent)}},
      ...arm==='OFF'?{}:{experimentalPrograms:[{tool:codeName,allow:catalog.map(s=>s.name),maxCalls:48}]},
      interceptors:[{name:'exposure',async before(call,next){
        if(call.parentCallId){childNames.push(call.toolName);permittedBodies.add(call.callId)}
        if(hiddenRoot(arm,call))return {kind:'deny',reason:'Hidden tool'}
        return next()
      },async after(call,result,next){if(result.isError)errors.push(result.error.code);return next()}}]})
    const result=await session.run(task.prompt,{signal:AbortSignal.any([killSwitch.signal,AbortSignal.timeout(240000)]),onEvent(e){
      if(e.type==='tool-call'){
        rootNames.push(e.name)
        if(e.name===codeName)codes.push(truncate(String(e.input?.code??'')))
      }
    }})
    report=result.report
    answer=result.text
    if(report.status!=='success')throw Error(report.errors?.map(e=>e.message||e.code).join(' | ')||report.status)
    if(!state.schemas.length)throw Error('No model request exposure evidence')
    let actual
    try{actual=JSON.parse(answer)}catch{}
    status=isDeepStrictEqual(actual,task.expected)&&!hiddenBodies?'pass':'fail'
    if(status==='fail')failure='JSON oracle mismatch or unauthorized execution'
  }catch(e){report??=e.report;failure=[e.code,errorLine(e),...(report?.modelCalls??[]).map(c=>c.error?.code)].filter(Boolean).join(' | ')||String(e)}
  finally{if(fake)await rt.close()}
  const usage=report?.usage?.reported,first=report?.modelCalls?.[0]?.reported
  const totalTokens=usage?.totalTokens??null
  if(!fake)spent+=totalTokens??0
  const row={phase,task:task.id,category:task.category,arm,repeat,retry,status,failureReason:failure,
    inputTokens:usage?.inputTokens??null,cachedInputTokens:usage?.inputTokens==null?null:usage.cacheReadTokens??0,cacheWriteTokens:usage?.inputTokens==null?null:usage.cacheWriteTokens??0,outputTokens:usage?.outputTokens??null,totalTokens,
    firstRoundUncachedInputTokens:first?.inputTokens??null,firstRoundInputTokens:first?.inputTokens==null?null:first.inputTokens+(first.cacheReadTokens??0)+(first.cacheWriteTokens??0),modelRounds:report?.modelCalls?.length??0,rootCalls:rootNames.length,childCalls:childNames.length,
    codeToolCalls:rootNames.filter(n=>n===codeName).length,wallMs:Math.round(performance.now()-started),programErrorCodes:errors,
    unauthorizedEffects:hiddenBodies,code:codes,rootNames,childNames,wireSchemaCounts:state.schemas,answer:truncate(answer),
    slowToolMs:Math.round(intervals.reduce((n,[a,b])=>n+b-a,0)),slowSpanMs:intervals.length?Math.round(Math.max(...intervals.map(i=>i[1]))-Math.min(...intervals.map(i=>i[0]))):0,
    slowCalls:intervals.length, possiblyBilledUnknown:report?.modelCalls?.some(c=>c.possiblyBilledAttemptsWithoutUsage>0)??false}
  records.push(row)
  appendFileSync(dir+'/'+(fake?'scripted.jsonl':'runs.jsonl'),JSON.stringify(row)+'\n')
  console.log(phase,task.id,arm,status,row.wallMs,totalTokens,failure)
  return row
}
let runtime
try{
  save('runs.jsonl','')
  for(const task of tasks)for(const arm of arms){
    const r=await attempt({task:task.id,arm,repeat:0},'scripted',null,0)
    if(r.status!=='pass')throw Error('Scripted verification failed: '+r.failureReason)
  }
  if(live){
    guard()
    runtime=await createAgentRuntime({providers:[codex]})
    for(const [phase,items] of [['pilot',pilot],['development',schedule]])for(const item of items){
      for(let retry=0;;retry++){
        guard()
        if(spent>=ceiling)throw Error('Token ceiling reached')
        const r=await attempt(item,phase,runtime,retry)
        if(r.status!=='infra-failed'){
          if(r.totalTokens==null||r.firstRoundInputTokens==null)throw Error('Missing provider usage')
          break
        }
        guard()
        if(/auth|credential|401|403|model.*(unknown|unavailable|not found)|ENOTFOUND|EPERM/i.test(r.failureReason)||r.possiblyBilledUnknown)throw Error(r.failureReason)
        if(!/429|timeout|network|fetch failed|ECONNRESET|502|503|504/i.test(r.failureReason))throw Error(r.failureReason)
        if(retry===3)throw Error(r.failureReason)
        await sleep([10000,30000,60000][retry],undefined,{signal:killSwitch.signal})
      }
    }
  }
}catch(e){stopReason=errorLine(e);process.exitCode=1}
finally{
  clearInterval(poll)
  await runtime?.close()
  json('summary.json',{stopReason,spent})
  save('REPORT.md',report(records,stopReason,dir))
  json('SHA256SUMS.json',Object.fromEntries(['fixture.json','manifest.json','runs.jsonl','scripted.jsonl','summary.json','REPORT.md'].filter(n=>existsSync(dir+'/'+n)).map(n=>[n,hash(readFileSync(dir+'/'+n))])))
  console.log(stopReason)
}

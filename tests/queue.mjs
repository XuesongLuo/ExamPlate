import {strict as assert} from 'node:assert'
import JSZip from 'jszip'
import {spawn,execFileSync} from 'node:child_process'
import {once} from 'node:events'
import {copyFileSync,appendFileSync,mkdirSync,readdirSync,readFileSync,writeFileSync} from 'node:fs'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'
import {chromium} from 'playwright'
import {temp,clear,binary,teacher} from './fixture.mjs'
const root=temp(),exe=join(root,'ExamJudge.exe'),base=join(root,'ExamJudgeData')
const snapshot=join(base,'simulation-v1.json')
let initialPath=process.env.PATH
let proc,browser,csrf,id=''
const url=teacher+'/studio/queue'
const read=async()=> (await fetch(url)).json()
const send=(action,key=csrf,body={id})=>fetch(url+'/'+action,{method:'POST',headers:{'content-type':'application/json','x-csrf-token':key},body:JSON.stringify(body)})
async function act(action){
 const r=await send(action)
 const q=await r.json()
 assert.ok(r.ok,q.message)
 return q
}
async function wait(check,ms=8000){
 const end=Date.now()+ms
 while(Date.now()<end){
  const q=await read()
  if(check(q))return q
  await delay(45)
 }
 throw Error('队列未到达预期状态 '+JSON.stringify(await read()).slice(0,300))
}
async function boot(env={}){
 const edr=join(process.cwd(),'judge/contract/node_modules/@nomicfoundation/edr-win32-x64-msvc/edr.win32-x64-msvc.node')
 proc=spawn(exe,[],{cwd:root,windowsHide:true,env:{...process.env,EXAMJUDGE_EDR:edr,PATH:initialPath,...env}})
 proc.stderr.pipe(process.stderr)
 await Promise.race([once(proc.stdout,'data',{signal:AbortSignal.timeout(10000)}),once(proc,'exit').then(()=>{throw Error('启动失败')})])
 csrf=(await (await fetch(teacher+'/admin/api/status')).json()).csrf
}
async function kill(){
 if(proc&&proc.exitCode===null&&proc.signalCode===null){
  const end=once(proc,'exit');proc.kill();await end
 }
}
try{
 copyFileSync(binary,exe)
 const shadow=join(root,'tools')
 let solc
 if(process.argv.includes('--fixtures')){
  solc=execFileSync('where.exe',['solc.exe'],{encoding:'utf8'}).split(/\r?\n/)[0]
  mkdirSync(shadow)
  copyFileSync(solc,join(shadow,'solc.exe'))
  initialPath=shadow+';'+initialPath
 }
 await boot()
 assert.equal((await read()).state,'Idle')
 assert.equal((await send('start','bad')).status,403)
 assert.ok(!(await send('start',csrf,{id,source:'forbidden'})).ok)
 if(process.argv.includes('--fixtures')){
  const ui=!process.argv.includes('--api-only')
  let page
  if(ui){
   browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
   page=await browser.newPage({viewport:{width:1366,height:940}})
   await page.goto(teacher)
   await page.getByRole('button',{name:'批量演练'}).click()
   await page.getByRole('button',{name:'运行内置样例'}).click()
  }else await act('fixtures')
  const started=await wait(q=>q.real)
  id=started.id
  assert.equal(started.total,8)
  const executing=q=>q.done===1&&q.running&&q.phase==='运行用例 1'
  const stage=async check=>{const q=await wait(q=>q.state==='Retry'||check(q),90000)
   if(q.state==='Retry')throw Error(JSON.stringify(q.history.at(-1)))
   return q}
  await stage(executing)
  await delay(450)
  const self=await fetch(teacher+'/studio/selftest/python',{method:'POST',headers:{'x-csrf-token':csrf}})
  assert.ok(!self.ok)
  assert.equal((await act('stop')).state,'Stopping')
  const stopped=await wait(q=>q.state==='Stopped',15000)
  assert.equal(stopped.done,1)
  assert.equal(stopped.history.at(-1).result,'教师停止')
  const scratch=()=>readdirSync(base).filter(f=>f.startsWith('batch-'))
  assert.deepEqual(scratch(),[])
  console.log('停止后已清理，独占引擎通过')
  await act('resume')
  await stage(executing)
  await delay(500)
  assert.equal(scratch().length,1)
  await kill()
  await boot()
  const interrupted=await read()
  assert.equal(interrupted.state,'Retry',JSON.stringify(interrupted))
  assert.equal(interrupted.done,1)
  assert.deepEqual(scratch(),[])
  assert.equal(interrupted.history.at(-1).result,'进程中断')
  console.log('强制退出与中断目录恢复通过')
  await act('retry')
  await stage(executing)
  await act('pause')
  const paused=await stage(q=>q.state==='Paused')
  assert.equal(paused.done,2)
  const timeout=paused.history.at(-1)
  assert.equal(timeout.result,'运行超时')
  const c=timeout.evidence.cases[0]
  assert.equal(c.actual.trim(),'5')
  assert.ok(c.phase.processes>=2&&c.phase.ms>=3000)
  console.log('超时、子进程与暂停通过')
  assert.match(paused.version,/^[0-9a-f]{64}$/)
  assert.equal(paused.manifest.tasks.length,8)
  assert.equal(Object.keys(paused.manifest.tools).length,5)
  const frozen=paused.version
  const changed=async (action,reason)=>{
   await act(action)
   const q=await wait(q=>q.state==='Retry',60000)
   assert.equal(q.version,frozen)
   assert.equal(q.done,2)
   assert.deepEqual(q.history.slice(0,paused.history.length),paused.history)
   assert.match(q.history.at(-1).evidence.error,reason)
   assert.deepEqual(scratch(),[])
  }
  // Change only a disposable copy. It must be rejected before any fixture starts.
  appendFileSync(join(shadow,'solc.exe'),'version-control')
  await changed('resume',/Solidity 工具链.*第 8 项/)
  if(ui){
   await page.reload()
   await page.getByRole('button',{name:'批量演练'}).click()
   await page.getByText(/版本变化：Solidity/).first().waitFor()
   await page.getByText('批次版本',{exact:false}).first().click()
   mkdirSync('target/queue',{recursive:true})
   await page.screenshot({path:'target/queue/versions.png',fullPage:true})
  }
  copyFileSync(solc,join(shadow,'solc.exe'))
  await kill();await boot({COMPUTERNAME:'EXAMJUDGE-DIFFERENT-HOST'})
  await changed('retry',/电脑或系统环境/)
  await kill();await boot()
  await act('retry')
  console.log('同路径工具替换、模拟换机、原环境恢复及保留已完成记录通过')
  const end=await stage(q=>q.state==='Done')
  const rows=end.history.filter(a=>a.evidence?.build)
  assert.ok(rows.every(a=>a.evidence.version===frozen))
  assert.deepEqual(rows.map(a=>a.result),['通过','运行超时','输出错误','编译错误','通过','通过','通过','编译通过'])
  for(const a of rows){
   const {build,link,cases}=a.evidence
   assert.ok(build.isolated)
   if(link)assert.ok(link.isolated)
   assert.ok(cases.every(c=>c.phase.isolated))
   if(a.result==='通过')assert.ok(cases.length===2&&cases.every(c=>c.actual.trim()===c.expected))
  }
  assert.equal(rows[7].evidence.cases.length,0)
  assert.equal(rows[2].evidence.cases[0].actual.trim(),'4')
  assert.notEqual(rows[3].evidence.build.exit,0)
  assert.ok(end.history.every((a,i)=>a.end>=a.start&&(!i||a.start>=end.history[i-1].end)))
  assert.deepEqual(scratch(),[])
  const review=async()=> (await fetch(url+'/review')).json()
  const edit=async(body,ok=true)=>{
   const res=await send('review',csrf,body)
   const value=await res.json()
   assert.equal(res.ok,ok,JSON.stringify(value).slice(0,150))
   return value
  }
  const first=await review()
  assert.equal(first.package?.id,id,first.message)
  const apply=p=>({action:'Import',package:p})
  for(const damage of [p=>delete p.items[7].evidence.build,p=>delete p.items[0].evidence.cases[0].actual,p=>p.id='wrong',p=>p.version='old',p=>p.items.pop()]){
   const p=structuredClone(first.package);damage(p)
   await edit(apply(p),false)
   assert.deepEqual(await review(),first)
  }
  const accepted=await edit(apply(first.package))
  assert.deepEqual(accepted.rows.map(r=>r.suggestion),[500,0,0,0,500,500,500,null])
  await edit({action:'Withdraw',id,generation:0})
  await edit(apply(first.package),false)
  const pkg=(await review()).package
  const mark={action:'Confirm',id,generation:1,index:1,cents:0,revision:0,reason:'超时未退出'}
  if(ui){
   await page.reload()
   await page.getByRole('button',{name:'批量演练'}).click()
   await page.getByText('已完成',{exact:true}).waitFor()
   await page.getByLabel('仅看异常和未通过').check()
   await page.getByText('运行超时 · 详情',{exact:true}).click()
   await page.locator('details[open]').getByText(/预期 5，实际 5/).first().waitFor()
   mkdirSync('target/queue',{recursive:true})
   await page.evaluate(()=>window.scrollTo(0,0))
   await page.screenshot({path:'target/queue/fixtures.png',fullPage:true})
   await page.getByRole('button',{name:'核验本批并生成建议分'}).click()
   await page.getByRole('button',{name:'复核',exact:true}).nth(1).click()
   await page.getByLabel('复核说明').fill(mark.reason)
   await page.getByRole('button',{name:'确认分数'}).click()
   await page.getByText(/已确认 1 \/ 8/).waitFor()
   await page.locator('.review').screenshot({path:'target/queue/grading.png',style:'header.studio{visibility:hidden}'})
   await browser.close();browser=null
  }else{
   await edit(apply(pkg));await edit(mark)
  }
  await edit(mark,false)
  await edit({...mark,revision:1,cents:501},false)
  await edit({...mark,revision:1,cents:125,reason:' '},false)
  await edit({action:'Withdraw',id,generation:1},false)
  const revised=await edit({...mark,revision:1,cents:125,reason:'人工给步骤分'})
  assert.equal(revised.changes.length,2)
  assert.equal(revised.changes[0].cents,0)
  assert.equal(revised.rows[1].confirmed,125)
  assert.deepEqual(await edit(apply(pkg)),revised)
  const xlsx=await fetch(url+'/review/'+id+'/xlsx')
  assert.ok(xlsx.ok)
  const zip=await JSZip.loadAsync(await xlsx.arrayBuffer())
  const xml=await zip.file('xl/worksheets/sheet1.xml').async('string')
  assert.match(xml,/<c r="E3"[^>]*><v>1\.25<\/v>/)
  assert.doesNotMatch(xml,/<c r="E2"/)
  await kill();await boot()
  assert.deepEqual(await review(),revised)
  assert.deepEqual((await read()).history,end.history)
  assert.equal((await (await fetch(teacher+'/studio/list')).json()).rows.length,0)
  await kill()
  await boot({PATH:join(process.env.SystemRoot,'System32')})
  id=(await act('fixtures')).id
  const archived=readdirSync(base).filter(name=>/^simulation-[a-f0-9]{64}\.json$/.test(name))
   .map(name=>JSON.parse(readFileSync(join(base,name),'utf8')).batch).find(b=>b.id===pkg.id)
  assert.deepEqual(archived.review.changes,revised.changes)
  const missing=await wait(q=>q.state==='Retry',30000)
  assert.equal(missing.done,0)
  assert.match(missing.history[0].evidence.error,/未找到/)
  assert.equal((await act('archive')).state,'Idle')
  await kill();await boot()
  assert.equal((await read()).invalid,false)
  assert.equal((await read()).state,'Idle')
  console.log('五种工具链、8 个真实样例、结果包校验、复核改分与导出、重启保留、缺失工具与归档通过')
 }else{
 browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
 const t=await browser.newPage({viewport:{width:1366,height:900}})
 t.setDefaultTimeout(8000)
 const click=name=>t.getByRole('button',{name,exact:true}).click()
 await t.goto(teacher)
 await click('批量演练')
 await click('开始演练')
 id=(await wait(q=>q.state==='Running')).id
 assert.ok(!(await send('start')).ok)
 await wait(q=>q.done>=5)
 await click('暂停')
 const paused=await wait(q=>q.state==='Paused')
 assert.ok(paused.eta>0)
 await delay(550)
 assert.deepEqual((await read()).history,paused.history)
 await t.getByText('已暂停',{exact:true}).waitFor()
 mkdirSync('target/queue',{recursive:true})
 await t.screenshot({path:'target/queue/paused.png',fullPage:true})
 await click('继续')
 await wait(q=>q.history.at(-1)?.end===null)
 t.once('dialog',d=>d.accept())
 await click('停止')
 const stopped=await wait(q=>q.state==='Stopped')
 assert.equal(stopped.history.at(-1).result,'教师停止')
 await click('继续')
 await wait(q=>q.done>stopped.done && q.history.at(-1)?.end===null)
 // Kill while the recorded item is running. Closing Chromium first can outlast it.
 await kill()
 await browser.close();browser=null
 const prior=JSON.parse(readFileSync(snapshot)).batch
 await boot()
 const recovered=await read()
 assert.equal(recovered.id,id)
 assert.equal(recovered.state,'Retry')
 assert.equal(recovered.done,prior.done)
 assert.equal(recovered.history.at(-1).result,'进程中断')
 assert.deepEqual(recovered.history.slice(0,-1),prior.history.slice(0,-1))
 console.log('暂停、停止、强制退出、重启恢复与已完成结果核对通过')
 for(const fault of ['cleanup','disk']){
  const pair=await Promise.all([send('retry'),send('retry')])
  assert.equal(pair.filter(r=>r.ok).length,1)
  await act(fault)
  const retry=await wait(q=>q.state==='Retry')
  assert.equal(retry.history.at(-1).result,fault==='disk'?'磁盘告警':'清理失败')
  await delay(500)
  assert.deepEqual((await read()).history,retry.history)
  assert.ok(!(await send('resume')).ok)
 }
 await act('retry')
 const end=await wait(q=>q.state==='Done',65000)
 const results=end.history.filter(a=>['通过','运行超时','输出错误','编译错误'].includes(a.result))
 assert.deepEqual(results.map(a=>a.index),Array.from({length:80},(_,i)=>i))
 assert.equal(end.done,80)
 assert.equal(end.eta,0)
 assert.equal(new Set(results.map(a=>end.languages[a.index%5])).size,5)
 assert.equal(new Set(results.map(a=>a.result)).size,4)
 assert.ok(end.history.every((a,i)=>a.end>=a.start&&(!i||a.start>=end.history[i-1].end)))
 assert.equal((await (await fetch(teacher+'/studio/list')).json()).rows.length,0)
 await kill();await boot()
 assert.deepEqual((await read()).history,end.history)
 const next=await act('start')
 assert.notEqual(next.id,id)
 assert.ok(!(await send('stop')).ok)
 assert.equal(readdirSync(base).filter(f=>/^simulation-[0-9a-f]{64}\.json$/.test(f)).length,1)
 await kill()
 const corrupt=JSON.parse(readFileSync(snapshot));corrupt.batch.done=79
 writeFileSync(snapshot,JSON.stringify(corrupt))
 await boot()
 assert.ok((await read()).invalid)
 assert.ok(!(await send('start')).ok)
 assert.equal((await fetch(teacher+'/studio/list')).status,200)
 console.log('40 份 × 2 题串行无重叠、并发重试去重、故障阻断、归档、损坏保护通过')
 }
}finally{
 await browser?.close()
 await kill()
 clear(root)
}

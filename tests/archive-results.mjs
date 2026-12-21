import {strict as assert} from 'node:assert'
import {copyFileSync,mkdirSync,readFileSync} from 'node:fs'
import {join} from 'node:path'
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {chromium} from 'playwright'
import Zip from 'jszip'
import {binary,teacher} from './fixture.mjs'

export async function checkArchive(root,file,other,exam,config,mockAI){
 const exe=join(root,'ExamJudge.exe')
 copyFileSync(binary,exe)
 let proc,browser,csrf
 const boot=async()=>{
  proc=spawn(exe,[],{cwd:root,windowsHide:true,env:{...process.env,DEEPSEEK_API_KEY:mockAI?'mock-only':''}})
  proc.stderr.pipe(process.stderr)
  await once(proc.stdout,'data',{signal:AbortSignal.timeout(12000)})
  csrf=(await (await fetch(teacher+'/admin/api/status')).json()).csrf
 }
 const kill=async()=>{
  if(proc&&proc.exitCode===null&&proc.signalCode===null){
   const end=once(proc,'exit');proc.kill();await end
  }
 }
 const request=async(path,body)=>{
  const r=await fetch(teacher+path,{method:body?'POST':'GET',headers:{'x-csrf-token':csrf,'content-type':'application/json'},body:Buffer.isBuffer(body)?body:JSON.stringify(body)})
  const data=await r.json()
  if(!r.ok)throw Error(data.message??r.status)
  return data
 }
 const open=async file=>{
  const stage=await request('/studio/preview',readFileSync(file))
  return (await request('/studio/confirm/'+stage.token,{})).key
 }
 try{
  await boot()
  const key=await open(file),otherKey=await open(other)
  assert.notEqual(key,otherKey)
  const path=k=>'/w/'+k+'/admin/api/'
  const base=path(key),judge=base+'judge',peer=path(otherKey)+'judge'
  const review=()=>request(base+'exams/'+exam+'/review')
  const confirm=async p=>{
   const r=await fetch(teacher+base+'attempts/'+p.student.id+'/grades',{method:'PUT',headers:{'content-type':'application/json','x-csrf-token':csrf},body:JSON.stringify({item_id:'Q01',version:0,status:'已确认',scores:[400,200],notes:[],comment:'',reason:'教师核对'})})
   assert.ok(r.ok,await r.text())
  }
  await confirm((await review()).papers[0])
  const old=await review()
  const create={exam,item:'Q01',config:{...config,environment:'f'.repeat(64),image:undefined}}
  const {id}=await request(judge,create)
  assert.equal((await request(peer,create)).id,id)
  const act=(op,args={},url=judge)=>request(url+'/'+id,{op,...args})
  const detail=()=>request(judge+'/'+id)
  const result=(p,wrong=-1)=>({protocol:2,rows:p.tasks.map(({token,binding})=>({token,binding,results:config.cases.map((c,i)=>({status:'ok',output:i===wrong?'wrong':c.expected}))}))})
  const ref=await act('dispatch')
  assert.equal(ref.protocol,2)
  assert.equal(ref.environment,create.config.environment)
  assert.equal(ref.tasks[0].source,null)
  await act('dispatch',{},peer)
  await assert.rejects(act('import',result(ref),peer),/不属于/)
  await assert.rejects(act('import',{...result(ref),protocol:1}),/协议/)
  await act('preview',result(ref))
  await assert.rejects(act('queue'),/参考验证/)
  await act('import',result(ref))
  assert.equal((await act('queue')).added,2)
  const packet=await act('dispatch')
  assert.doesNotMatch(JSON.stringify(packet),/SECRET|模拟甲|模拟乙|测试班|私有/)
  assert.notEqual(packet.tasks[0].binding.target,packet.tasks[1].binding.target)
  const good=result(packet,1)
  for(const damage of [r=>delete r.results[0].output,r=>r.binding.round++,r=>r.binding.target='bad',r=>r.binding.environment.windows='bad',r=>r.token=good.rows[0].token]){
   const bad=structuredClone(good);damage(bad.rows[1])
   await assert.rejects(act('import',bad))
   assert.equal((await detail()).jobs.filter(j=>j.state==='已派发').length,2)
  }
  const pending=(await detail()).jobs.find(j=>j.student==='0001')
  await act('retry',{job:pending.id})
  await assert.rejects(act('import',good))
  const retry=await act('dispatch')
  const replacement=result(retry,1)
  good.rows[0]=replacement.rows[0]
  assert.equal(retry.tasks[0].binding.round,2)
  const before=await review()
  assert.equal((await act('preview',good)).preview.length,2)
  assert.deepEqual(await review(),before)
  browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
  const t=await browser.newPage({viewport:{width:1440,height:940}})
  t.setDefaultTimeout(9000)
  await t.goto(teacher)
  await t.locator('.record').filter({hasText:key.slice(0,12)}).getByRole('button').click()
  await t.getByRole('button',{name:'判题',exact:true}).click()
  await t.getByText(/模拟甲.*第 2 轮/).first().waitFor()
  const rejected=await fetch(teacher+judge+'/environment/Java',{method:'POST',headers:{'content-type':'application/json','x-csrf-token':csrf},body:JSON.stringify({version:id})})
  assert.equal(rejected.status,422)
  assert.match((await rejected.json()).message,/未匹配可信样例/)
  await t.getByText('手动交换任务与结果文件').click()
  const choose=()=>t.getByLabel('导入可信结果包').setInputFiles({name:'results.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(good))})
  let prompt=''
  t.once('dialog',async d=>{prompt=d.message();await d.dismiss()})
  await choose()
  await t.waitForFunction(()=>!document.querySelector('[inert]'))
  assert.match(prompt,/保留确认分/)
  assert.deepEqual(await review(),before)
  t.once('dialog',d=>d.accept())
  await choose()
  await t.getByText(/已导入 2 项/).waitFor()
  await t.getByText('4 / 人工',{exact:true}).first().waitFor()
  mkdirSync('target/portable',{recursive:true})
  await t.screenshot({path:'target/portable/results.png',fullPage:true})
  await assert.rejects(act('import',good))
  const records=await detail()
  const first=records.jobs.find(j=>j.student==='0001'),second=records.jobs.find(j=>j.student==='0002')
  assert.equal(first.eligible,0)
  assert.equal(second.eligible,1)
  await assert.rejects(request(judge+'/ai/'+first.id,{}),/仅可复核/)
  if(mockAI){
   await assert.rejects(request(judge+'/ai/'+second.id,{}))
   await request(judge+'/ai/'+second.id,{})
   assert.equal((await detail()).jobs.find(j=>j.id===second.id).ai[0].cents,450)
  }
  await act('rejudge',{job:first.id})
  const failed=result(await act('dispatch'))
  failed.rows[0].results[3]={status:'system',detail:'工具不可用'}
  await act('import',failed)
  const fault=(await detail()).jobs[0]
  assert.equal(fault.state,'待重试')
  assert.equal(fault.scores,null)
  assert.equal((await review()).papers[0].items[0].grade.total,600)
  await act('retry',{job:fault.id})
  const newer=result(await act('dispatch'),2)
  await act('import',newer)
  const saved=await review()
  const item=saved.papers[0].items[0]
  assert.equal(item.suggestion,'[300,null]')
  assert.equal(item.grade.total,600)
  assert.deepEqual(item.grade,old.papers[0].items[0].grade)
  assert.equal(saved.papers[1].items[0].suggestion,'[400,null]')
  assert.equal(saved.papers[1].items[0].grade.total,null)
  assert.equal((await fetch(teacher+base+'exams/'+exam+'/export')).status,409)
  await confirm(saved.papers[1])
  const final=await review()
  const book=await Zip.loadAsync(await (await fetch(teacher+base+'exams/'+exam+'/export')).arrayBuffer())
  const xml=await book.file('xl/worksheets/sheet2.xml').async('string')
  assert.match(xml,/<c r="F2"[^>]*><v>4<\/v>/)
  assert.match(xml,/<c r="L2"[^>]*><v>3<\/v>/)
  await browser.close();browser=null
  await kill();await boot()
  assert.deepEqual(await review(),final)
  await assert.rejects(act('import',newer),/已导入/)
  assert.deepEqual((await detail()).jobs.filter(j=>j.student==='0001').map(j=>j.round),[4,3,2,1])
  assert.equal((await request(peer+'/'+id)).jobs[0].state,'已派发')
  console.log('档案隔离、整包回滚、撤回重派、预览取消、分项建议、重判保分、Excel 与重启通过')
 }finally{
  if(browser)await browser.close()
  await kill()
 }
}

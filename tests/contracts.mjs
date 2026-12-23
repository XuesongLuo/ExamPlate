// Full submission, immutable exam archive, local reference validation and EVM grading.
import {strict as assert} from 'node:assert'
import {copyFileSync,mkdirSync,readFileSync,existsSync,readdirSync} from 'node:fs'
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {setTimeout as delay} from 'node:timers/promises'
import {join,dirname} from 'node:path'
import {chromium} from 'playwright'
import {binary,start,student,teacher,temp,clear,cleanJudgeEnv} from './fixture.mjs'
const root=temp(),out='target/contracts'
const offline=process.argv.includes('--offline')
const exe=offline?binary:join(root,'ExamJudge.exe')
const work=join(dirname(exe),'ExamJudgeData','solidity-work-v1')
const text=name=>readFileSync('judge/contract/'+name,'utf8').replaceAll('\r\n','\n')
const ref=JSON.parse(text('reference.json')),fixed=JSON.parse(text('readonly.json')),box=text('Box.sol')
const plan=JSON.parse(text('Box.tests.json'))
const key='contracts/StudentManager.sol'
const missing={...ref,[key]:ref[key].replace('require(msg.sender==reward);','')}
const invalid={...ref,[key]:'pragma solidity ^0.8.20; contract StudentManager { uint x = ; }'}
const answers=[ref,missing,missing,ref,invalid,{...ref,[key]:ref[key]+'// unknown'}]
const files=Object.keys({...fixed,...ref}).map((path,i)=>({path,source:fixed[path]??'pragma solidity ^0.8.20;',editable:i>=2,default_open:i===2}))
const groups=['deploy','register','task','permission','redeem','event']
const points=[200,300,300,400,400,200,200]
let app,browser,proc
async function boot(args){
 proc=spawn(exe,args,{cwd:root,windowsHide:true,env:offline?cleanJudgeEnv(root):{...process.env,DEEPSEEK_API_KEY:'',EXAMJUDGE_EDR:join(process.cwd(),'judge/contract/node_modules/@nomicfoundation/edr-win32-x64-msvc/edr.win32-x64-msvc.node')}})
 proc.stderr.pipe(process.stderr)
 await once(proc.stdout,'data',{signal:AbortSignal.timeout(15000)})
}
async function stop(){
 if(proc&&proc.exitCode===null){const end=once(proc,'exit');proc.kill();await end}
}
try{
 mkdirSync(out,{recursive:true})
 if(!offline)copyFileSync(binary,exe)
 app=await start(root,join(root,'data'),join(root,'backup'))
 const admin=app.admin
 for(const [i,answer] of [box,JSON.stringify(ref)].entries()){
  const rubric=i?points.map((points,k)=>({name:['部署','注册','任务奖励','权限','兑换回滚','事件','人工'][k],points,guide:'合成验证'})):[{name:'存储',points:500,guide:'写入、事件和回滚'}]
  const coding={language:'Solidity',mode:i?'多文件项目':'独立编程',version:'0.8.30',rubric,files:i?files:[]}
  await admin('questions',{cells:['S0'+i,'合约','编程',i?'五文件积分项目':'Box 写入与回滚','','','','',answer,i?'20':'5',''],coding,enabled:true,update:false})
 }
 const items=(await admin('library')).bank.map(x=>x.q).sort((a,b)=>a.code.localeCompare(b.code))
 const paper=await admin('papers',{title:'合约部署与断言',items})
 const {id:exam}=await admin('exams',{title:'Solidity 本地链 · 合成答卷',paper_id:paper.id,classes:['演示班'],minutes:30})
 for(const [i,names] of [[],groups].entries()){
  const cases=i?names.map((input,rule)=>({input,expected:'PASS',public:false,rule,points:points[rule]})):
   plan.tests.map(({rule,points,name,steps})=>({input:JSON.stringify({name,steps}),expected:'PASS',public:false,rule:rule-1,points:Math.round(points*100)}))
  await admin('cases',{exam,item:'Q0'+(i+1),config:{image:'a'.repeat(64),memory:512,seconds:10,cases}})
 }
 for(const op of ['publish','start'])await admin('exams/'+exam+'/'+op,{})
 for(const [i,value] of answers.entries()){
  const headers={'content-type':'application/json'}
  const join=await fetch(student+'/api/join',{method:'POST',headers,body:JSON.stringify({exam_id:exam,student_no:'000'+(i+1),class_name:'演示班',name:'合成样例'+(i+1)})})
  assert.ok(join.ok,await join.text())
  headers.cookie=join.headers.get('set-cookie').split(';')[0]
  headers['x-session-tag']=(await (await fetch(student+'/api/attempt',{headers})).json()).session_tag

  const project={kind:'project',active_file_id:'f3',open_file_ids:['f3'],files:Object.values(value).map((source,k)=>({file_id:'f'+(k+3),source}))}
  const changes=[{item_id:'Q02',value:project,flagged:false}]
  if(i===0)changes.push({item_id:'Q01',value:box,flagged:false})
  if(i===1)changes.push({item_id:'Q01',value:box.replace('require(next <= 100, "limit");',''),flagged:false})
  const submitted=await fetch(student+'/api/submit',{method:'POST',headers,body:JSON.stringify({base_revision:0,request_id:crypto.randomUUID(),current_item_id:'Q01',changes})})
  assert.ok(submitted.ok,await submitted.text())
 }
 await admin('exams/'+exam+'/end',{unsubmitted:0})
 const file=(await admin('exams/'+exam+'/examzip',{})).target
 copyFileSync(file,join(out,'demo.examzip'))
 await app.stop();app=null
 await boot([file])
 const api=async url=>(await fetch(teacher+'/admin/api/'+url)).json()
 browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
 const page=await browser.newPage({viewport:{width:1440,height:960}})
 page.on('dialog',d=>d.accept())
 await page.goto(teacher)
 const click=name=>page.getByRole('button',{name,exact:true}).click()
 await click('判题')
 await click('新建用例版本')
 await page.locator('input[type=file][accept=".json"]').setInputFiles('judge/contract/Box.tests.json')
 await page.getByText(/已载入 4 个测试，共 5 分/).waitFor()
 await click('取消')
 for(const i of [0,1]){
  if(i)await page.getByLabel('判题题目').selectOption({index:i})
  await click('开始本机判题')
  await page.getByText(/本轮结束/).or(page.getByRole('alert')).first().waitFor({timeout:300000})
  const status=await page.locator('[role=status],[role=alert]').allTextContents()
  assert.match(status.join(' '),i?/完成 5 份，跳过 1 份/:/完成 2 份，跳过 0 份/)
  assert.ok(!existsSync(work))
  const id=(await api('judge')).versions.find(v=>v[2]==='Q0'+(i+1))[0]
  const {jobs}=await api('judge/'+id)
  const job=n=>jobs.find(j=>j.student==='000'+n)
  if(!i){
   assert.deepEqual(job(1).scores,[500])
   assert.match(job(1).details[3].detail,/回滚后仍为 7/)
   assert.deepEqual(job(2).scores,[350])
   assert.deepEqual(job(2).details.map(d=>d.awarded),[100,150,100,0])
   assert.match(job(2).details[3].detail,/应回滚却成功/)
   console.log('单合约测试文件导入、满分 5 分及部分分 3.5 分通过')
  }else{
   const scores=[1,2,3,4].map(n=>{
    const j=job(n)
    assert.equal(j.scores[6],null)
    assert.ok(j.details.every(d=>d.run.isolated))
    assert.match(j.details[4].detail,/库存保持 1/)
    return j.scores.reduce((a,b)=>a+b,0)/100
   })
   assert.deepEqual(scores,[18,14,14,18])
   assert.equal(job(2).details[3].status,'断言失败')
   assert.match(job(2).details[3].detail,/应回滚却成功/)
   assert.equal(job(5).details[0].status,'编译错误')
   assert.equal(job(6).scores,null)
   assert.equal(job(6).details[0].skipped,true)
   assert.doesNotMatch(JSON.stringify(jobs),/bytecode|transactionHash|contractAddress/)
   console.log('五文件项目',scores,'人工未评分、编译诊断、未匹配跳过和清理通过')
  }
 }
 await browser.close();browser=null
 await stop()
 // Interrupt a live deployment, then recover only the engine-owned workspace.
 await boot([])
 const {csrf}=await api('status')
 const pending=fetch(teacher+'/studio/selftest/chain',{method:'POST',headers:{'x-csrf-token':csrf}}).catch(()=>null)
 const end=Date.now()+50000
 while(Date.now()<end){
  if(existsSync(join(work,'group-0','tools','edr.node'))&&existsSync(join(work,'active-profile')))break
  await delay(5)
 }
 assert.ok(existsSync(join(work,'group-0','tools','edr.node')))
 await stop();await pending
 assert.ok(existsSync(work))
 await boot([])
 assert.ok(!existsSync(work))
 assert.ok(readdirSync(dirname(work)).every(x=>!x.startsWith('solidity-work')))
 await stop()
 await boot([file])
 const versions=(await api('judge')).versions
 const id=versions.find(v=>v[2]==='Q02'&&v[3])[0]
 const saved=await api('judge/'+id)
 assert.deepEqual(saved.jobs.find(j=>j.student==='0001').scores,[200,300,300,400,400,200,null])
 const status=await api('status')
 const post=async(path,body)=>(await fetch(teacher+'/admin/api/'+path,{method:'POST',headers:{'x-csrf-token':status.csrf,'content-type':'application/json'},body:JSON.stringify(body)})).json()
 saved.config.cases[0].input='unknown'
 const bad=await post('judge',{exam,item:'Q02',config:saved.config})
 const refJob=(await api('judge/'+bad.id)).jobs[0]
 const fault=await post('judge/local/'+bad.id,{job:refJob.id})
 assert.equal(fault.state,'待重试')
 assert.equal((await api('judge/'+bad.id)).jobs[0].scores,null)
 assert.ok(!existsSync(work))
 console.log('未知测试组转待重试，未给零分')
 console.log('强制退出后重启清理通过，原档案评分保留')
}finally{
 await browser?.close()
 if(app)await app.stop()
 await stop()
 clear(root)
}

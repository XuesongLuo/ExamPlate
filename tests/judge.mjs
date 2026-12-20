import {readFileSync,writeFileSync} from 'node:fs'
import {DatabaseSync} from 'node:sqlite'
import Zip from 'jszip'
import {strict as assert} from 'node:assert'
import {createRequire} from 'node:module'
import {join} from 'node:path'
import {createServer} from 'node:http'
import {temp,clear,start,student,teacher} from './fixture.mjs'
const root=temp(),data=join(root,'判题测试'),backup=join(root,'独立备份')
let app,browser,mock
const calls=[]
const mockAI=process.argv.includes('--mock-ai')
try{
 if(mockAI){
  mock=createServer(async(req,res)=>{
   const bytes=[]
   for await(const b of req)bytes.push(b)
   calls.push(JSON.parse(Buffer.concat(bytes).toString()))
   const content=JSON.stringify({items:[{rule:0,cents:calls.length===1?600:450,reason:'循环条件有误'}]})
   res.end(JSON.stringify({choices:[{finish_reason:'stop',message:{content}}]}))
  })
  await new Promise((resolve,reject)=>mock.once('error',reject).listen(18082,'127.0.0.1',resolve))
 }
 app=await start(root,data,backup)
 const admin=app.admin
 const rubric=[5,2].map((v,i)=>({points:v*100,name:['功能','结构'][i],guide:'私有规则'}))
 const coding={language:'Java',mode:'独立编程',template:'class Main {}',rubric}
 await admin('questions',{cells:['J1','Java','编程','求偶数和','','','','','私有答案','7',''],coding,enabled:true,update:false})
 const items=(await admin('library')).bank.map(x=>x.q)
 const paper=await admin('papers',{title:'判题测试',items})
 const {id:exam}=await admin('exams',{title:'机房演练',paper_id:paper.id,classes:['测试班'],minutes:30})
 assert.equal((await admin('judge')).items[0].item,'Q01')
 assert.equal((await fetch(student+'/admin/api/judge')).status,404)
 assert.equal((await fetch(teacher+'/admin/api/judge',{method:'POST'})).status,403)
 const config={image:'a'.repeat(64),memory:512,seconds:10,cases:[0,100,200,200].map((points,i)=>({input:['demo','negative','mixed','zero'][i],expected:'SECRET'+i,rule:0,public:!i,points}))}
 const create=()=>admin('judge',{exam,item:'Q01',config})
 config.cases[1].points=99
 await assert.rejects(create)
 config.cases[1].points=100
 const {id}=await create()
 const alternative=await admin('papers',{title:'替换卷',items})
 await assert.rejects(admin('exams/'+exam+'/edit',{title:'替换卷测试',paper_id:alternative.id,classes:['测试班'],minutes:30,revision:0}),/已配置判题用例/)
 assert.equal((await admin('library')).exams[0].paper_id,paper.id)
 const url='judge/'+id,op=(op,d={})=>admin(url,{op,...d})
 await assert.rejects(op('queue'))
 await op('pause')
 await assert.rejects(op('dispatch'))
 await op('resume')
 const packet=await op('dispatch')
 assert.equal(packet.tasks[0].source,null)
 assert.doesNotMatch(JSON.stringify(packet),/SECRET|私有|测试班/)
 const rows=(p,wrong=-1,status='ok')=>p.tasks.map(t=>({token:t.token,results:config.cases.map((c,i)=>({status,output:i===wrong?'wrong':c.expected+'\r\n'}))}))
 await op('import',{rows:rows(packet,1)})
 await assert.rejects(op('queue'))
 const latest=async()=> (await admin(url)).jobs[0]
 await op('retry',{job:(await latest()).id})
 const ref=await op('dispatch')
 const incomplete=rows(ref)
 delete incomplete[0].results[1].output
 await assert.rejects(op('import',{rows:incomplete}),/成功用例缺少输出/)
 assert.equal((await latest()).state,'已派发')
 await op('import',{rows:rows(ref)})
 await assert.rejects(op('import',{rows:rows(ref)}))
 await admin('exams/'+exam+'/publish',{})
 await admin('exams/'+exam+'/start',{})
 const headers={'content-type':'application/json'}
 const r=await fetch(student+'/api/join',{method:'POST',headers,body:JSON.stringify({exam_id:exam,student_no:'0001',class_name:'测试班',name:'模拟甲'})})
 headers.cookie=r.headers.get('set-cookie').split(';')[0]
 const a=await (await fetch(student+'/api/attempt',{headers})).json()
 assert.doesNotMatch(JSON.stringify(a),/SECRET|私有|negative/)
 headers['x-session-tag']=a.session_tag
 const submit=await fetch(student+'/api/submit',{method:'POST',headers,body:JSON.stringify({base_revision:0,request_id:crypto.randomUUID(),current_item_id:'Q01',changes:[{item_id:'Q01',value:'class Main { int value; }',flagged:false}]})})
 assert.equal(submit.status,200)
 assert.equal((await op('queue',{group:'其他班'})).added,0)
 assert.equal((await op('queue')).added,1)
 assert.equal((await op('queue')).added,0)
 const lost=await op('dispatch')
 assert.doesNotMatch(JSON.stringify(lost),/模拟甲|0001测试|SECRET|私有|测试班/)
 await op('retry',{job:(await latest()).id})
 await assert.rejects(op('import',{rows:rows(lost)}))
 const send=async(wrong,status)=>{
  const p=await op('dispatch')
  await op('import',{rows:rows(p,wrong,status)})
  return latest()
 }
 const interrupted=rows(await op('dispatch'))
 interrupted[0].results[2]={status:'system',detail:'容器清理未确认，请检查判题机'}
 interrupted[0].results[3]={status:'system',detail:'本批已停止，检查判题机后重试'}
 await op('import',{rows:interrupted})
 const fault=await latest()
 assert.equal(fault.details[2].detail,'容器清理未确认，请检查判题机')
 assert.equal(fault.state,'待重试')
 assert.equal(fault.scores,null)
 const ai=j=>admin('judge/ai/'+j.id,{})
 assert.equal(fault.eligible,0)
 await assert.rejects(ai(fault),/仅可复核/)
 await op('retry',{job:fault.id})
 const pass=await send(-1)
 assert.equal(pass.eligible,0)
 await assert.rejects(ai(pass),/仅可复核/)
 await op('rejudge',{job:pass.id})
 const demo=await send(0)
 assert.equal(demo.eligible,0)
 await assert.rejects(ai(demo),/仅可复核/)
 await op('rejudge',{job:demo.id})
 const first=await send(1)
 assert.deepEqual(first.scores,[400,null])
 assert.equal(first.eligible,1)
 assert.equal(calls.length,0)
 if(mockAI){
  await assert.rejects(ai(first),/分值不合规/)
  assert.equal((await latest()).ai,null)
  assert.equal((await latest()).eligible,1)
  const require=createRequire(import.meta.url)
  browser=await require('playwright').chromium.launch({executablePath:process.env.CHROME_EXE})
  const t=await browser.newPage()
  t.setDefaultTimeout(5000)
  await t.goto(teacher)
  await t.getByRole('button',{name:'判题',exact:true}).click()
  t.once('dialog',d=>d.accept())
  await t.getByRole('button',{name:/AI 复核未通过答卷/}).click()
  await t.getByText('AI 已复核',{exact:true}).waitFor()
  await t.getByRole('button',{name:'阅卷',exact:true}).click()
  await t.getByText('采用 AI 建议 4.5 分').waitFor()
  await browser.close()
  browser=null
  assert.equal(calls.length,2)
  assert.doesNotMatch(JSON.stringify(calls),/SECRET|模拟甲|测试班|私有答案|negative|0001/)
  assert.equal(JSON.parse(calls[1].messages[1].content).rules.length,1)
  await assert.rejects(ai(first),/仅可复核/)
  const graded=(await admin('exams/'+exam+'/review')).papers[0].items[0]
  assert.equal(graded.grade.total,null)
  assert.equal(graded.suggestion,'[400,null]')
  assert.equal(JSON.parse(graded.ai_advice)[0].cents,450)
  console.log('模拟 DeepSeek、越界拒绝、隐私字段、跳过全通过与系统异常、批量复核及阅卷展示通过')
 }else await assert.rejects(ai(first),/DEEPSEEK_API_KEY/)
 const grade=await fetch(teacher+'/admin/api/attempts/'+a.attempt.id+'/grades',{method:'PUT',headers:{'content-type':'application/json','x-csrf-token':app.info.csrf},body:JSON.stringify({item_id:'Q01',version:0,status:'已确认',scores:[400,200],notes:[],comment:'',reason:'教师核对'})})
 assert.equal(grade.status,200)
 await op('rejudge',{job:first.id})
 const second=await send(2)
 assert.deepEqual(second.scores,[300,null])
 assert.equal(second.eligible,0)
 await assert.rejects(ai(second),/仅可复核/)
 const review=async()=> (await admin('exams/'+exam+'/review')).papers[0].items[0]
 assert.equal((await review()).grade.total,600)
 assert.equal((await review()).suggestion,'[300,null]')
 assert.equal((await review()).ai_advice,null)
 const require=createRequire(import.meta.url)
 const archive=await require('jszip').loadAsync(await (await fetch(teacher+'/admin/api/exams/'+exam+'/export')).arrayBuffer())
 assert.match(await archive.file('xl/sharedStrings.xml').async('string'),/用例建议分/)
 browser=await require('playwright').chromium.launch({executablePath:process.env.CHROME_EXE})
 const page=await browser.newPage()
 page.setDefaultTimeout(6000)
 await page.goto(teacher)
 await page.getByRole('button',{name:'判题',exact:true}).click()
 await page.getByText('3 / 人工',{exact:true}).waitFor()
 await page.getByRole('button',{name:'阅卷',exact:true}).click()
 await page.getByText('采用建议 3 分',{exact:true}).waitFor()
 await browser.close()
 browser=null
 await create()
 assert.equal((await review()).suggestion,null)
 await assert.rejects(op('dispatch'))
 assert.equal((await admin(url)).jobs.length,8)
 assert.equal(calls.length,mockAI?2:0)
 if(process.argv.includes('--archive')){
  const join=await fetch(student+'/api/join',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({exam_id:exam,student_no:'0002',class_name:'测试班',name:'模拟乙'})})
  const secondHeaders={'content-type':'application/json',cookie:join.headers.get('set-cookie').split(';')[0]}
  secondHeaders['x-session-tag']=(await (await fetch(student+'/api/attempt',{headers:secondHeaders})).json()).session_tag
  const response=await fetch(student+'/api/submit',{method:'POST',headers:secondHeaders,body:JSON.stringify({base_revision:0,request_id:crypto.randomUUID(),current_item_id:'Q01',changes:[{item_id:'Q01',value:'class Main { int value2; }',flagged:false}]})})
  assert.equal(response.status,200)
 }
 await admin('exams/'+exam+'/end',{unsubmitted:0})
 const out=await admin('exams/'+exam+'/examzip',{})
 const packed=await Zip.loadAsync(readFileSync(out.target),{checkCRC32:true})
 const path=join(root,'核对用例.db')
 writeFileSync(path,await packed.file('review.db').async('nodebuffer'))
 const db=new DatabaseSync(path,{readOnly:true})
 try{
  assert.equal(out.manifest.exam.case_versions,2)
  const row=db.prepare('SELECT config FROM judge_versions WHERE id=?').get(id)
  assert.equal(JSON.parse(row.config).cases[1].expected,'SECRET1')
  assert.equal(db.prepare('SELECT count(*) n FROM judge_jobs WHERE token IS NOT NULL').get().n,0)
  assert.match(db.prepare('SELECT private_json FROM exam_items').get().private_json,/私有答案/)
  assert.match(db.prepare('SELECT value FROM snapshots').get().value,/int value/)
 }finally{db.close()}
 if(process.argv.includes('--archive')){
  await admin('judge/'+(id+1),{op:'pause'})
  const other=await admin('exams/'+exam+'/examzip',{})
  await app.stop();app=null
  const {checkArchive}=await import('./archive-results.mjs')
  await checkArchive(root,out.target,other.target,exam,config,mockAI)
 }
 console.log('考试包内编程源码、私有答案、用例版本与任务令牌清理通过')
 console.log('版本冻结、参考验证、越权拒绝、重发撤回、故障无分、4/5 与 3/5、确认分保护、导出及浏览器显示通过')
}finally{
 mock?.close()
 if(browser)await browser.close()
 if(app)await app.stop()
 clear(root)
}

// Synthetic frozen exam, real local toolchains. No hand-written judge results.
import {strict as assert} from 'node:assert'
import {copyFileSync,mkdirSync,readFileSync} from 'node:fs'
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {join} from 'node:path'
import {chromium} from 'playwright'
import {binary,start,student,teacher,temp,clear,cleanJudgeEnv} from './fixture.mjs'
const root=temp(),out='target/local'
const builtins=readFileSync('src/backup/studio/engine.rs','utf8').replaceAll('\r\n','\n')
const keys=['PY','JAVA','C','CPP']
const languages=['Python','Java','C','C++']
const programs=keys.map(key=>builtins.split('const '+key+': &str = r#"')[1].split('"#;')[0].trimEnd())
const local=readFileSync('src/backup/studio/engine/local.rs','utf8').replaceAll('\r\n','\n')
const sample=key=>local.split('const '+key+': &str =')[1].trimStart().slice(3).split('"#;')[0]
const variants=[programs,['print(4)',...['JAVA_WRONG','C_WRONG','CPP_WRONG'].map(sample)],
 ['pass',...['JAVA_BAD','NATIVE_BAD','NATIVE_BAD'].map(sample)]]
const answers=[programs[0],'print(4)','pass','if :','print(5,flush=True)\nwhile True: pass','print(77)']
let app,browser,proc
try{
 mkdirSync(out,{recursive:true})
 app=await start(root,join(root,'data'),join(root,'backup'))
 const admin=app.admin
 const rubric=[{name:'功能',points:500,guide:'用例计分'},{name:'可读性',points:100,guide:'教师评阅'}]
 for(const [i,language] of languages.entries()){
  const coding={language,mode:'独立编程',template:'',rubric}
  await admin('questions',{cells:['L0'+i,'程序设计','编程',language+' · 输入两个整数，输出它们的和。','','','','',programs[i],'6',''],coding,enabled:true,update:false})
 }
 const items=(await admin('library')).bank.map(x=>x.q).sort((a,b)=>a.code.localeCompare(b.code))
 const paper=await admin('papers',{title:'四种语言加法 · 合成试卷',items})
 const {id:exam}=await admin('exams',{title:'本机判题联调 · 合成答卷',paper_id:paper.id,classes:['演示班'],minutes:30})
 const config={image:'a'.repeat(64),memory:512,seconds:3,cases:[
  {input:'2 3\n',expected:'5',rule:0,public:false,points:200},
  {input:'-2 6\n',expected:'4',rule:0,public:false,points:300}
 ]}
 for(let i=1;i<=4;i++)await admin('cases',{exam,item:'Q0'+i,config})
 for(const op of ['publish','start'])await admin('exams/'+exam+'/'+op,{})
 for(const [i,value] of answers.entries()){
  const headers={'content-type':'application/json'}
  const join=await fetch(student+'/api/join',{method:'POST',headers,body:JSON.stringify({exam_id:exam,student_no:'000'+(i+1),class_name:'演示班',name:'合成样例'+(i+1)})})
  assert.ok(join.ok,await join.text())
  headers.cookie=join.headers.get('set-cookie').split(';')[0]
  headers['x-session-tag']=(await (await fetch(student+'/api/attempt',{headers})).json()).session_tag
  const changes=(variants[i]??[value]).map((v,k)=>({item_id:'Q0'+(k+1),value:v,flagged:false}))
  const submitted=await fetch(student+'/api/submit',{method:'POST',headers,body:JSON.stringify({base_revision:0,request_id:crypto.randomUUID(),current_item_id:'Q01',changes})})
  assert.ok(submitted.ok,await submitted.text())
 }
 await admin('exams/'+exam+'/end',{unsubmitted:0})
 const file=(await admin('exams/'+exam+'/examzip',{})).target
 copyFileSync(file,join(out,'demo.examzip'))
 await app.stop();app=null
 const offline=process.argv.includes('--offline')
 const exe=offline?binary:join(root,'ExamJudge.exe')
 if(!offline)copyFileSync(binary,exe)
 let launchEnv=offline?cleanJudgeEnv(root):{...process.env,DEEPSEEK_API_KEY:''}
 if(process.argv.includes('--portable')){
  assert.ok(launchEnv.EXAMJUDGE_TOOLS)
  launchEnv={...cleanJudgeEnv(root),EXAMJUDGE_TOOLS:launchEnv.EXAMJUDGE_TOOLS}
 }
 proc=spawn(exe,[file],{cwd:root,windowsHide:true,env:launchEnv})
 proc.stderr.pipe(process.stderr)
 await once(proc.stdout,'data',{signal:AbortSignal.timeout(15000)})
 const base=teacher+'/admin/api/'
 const get=async url=> (await fetch(base+url)).json()
 const {csrf}=await get('status')
 const post=(url,body)=>fetch(base+url,{method:'POST',headers:{'content-type':'application/json','x-csrf-token':csrf},body:JSON.stringify(body)})
 browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
 const page=await browser.newPage({viewport:{width:1440,height:970}})
 page.setDefaultTimeout(12000)
 page.on('dialog',d=>d.accept())
 await page.goto(teacher)
 const click=name=>page.getByRole('button',{name,exact:true}).click()
 await click('判题')
 const run=async expected=>{
  await click('开始本机判题')
  await page.getByText(/本轮结束|已停止 · 完成/).or(page.getByRole('alert')).first().waitFor({timeout:120000})
  const status=await page.locator('[role=status],[role=alert]').allTextContents()
  assert.match(status.join(' '),expected)
  await page.locator('[inert]').waitFor({state:'detached'})
 }
 for(const [i,language] of languages.entries()){
  if(i)await page.getByLabel('判题题目').selectOption({index:i})
  await run(i?/完成 3 份，跳过 0 份/:/完成 5 份，跳过 1 份/)
  const info=await get('judge')
  const id=info.versions.find(v=>v[2]==='Q0'+(i+1))[0]
  const {jobs}=await get('judge/'+id)
  const j=n=>jobs.find(row=>row.student==='000'+n)
  assert.deepEqual(j(1).scores,[500,null])
  assert.ok(j(1).details.every(d=>d.local&&d.run.isolated&&d.run.exit===0))
  assert.ok(j(1).details[0].build.isolated)
  assert.ok(!JSON.stringify(jobs).includes('import sys'))
  assert.deepEqual(j(2).scores,[300,null])
  if(i){
   assert.deepEqual(j(3).scores,[0,null])
   assert.ok(j(3).details.every(d=>d.status==='编译错误'))
   assert.ok(j(3).details[0].build.isolated)
  }else{
   assert.equal(j(3).details[0].detail,'无输出')
   assert.equal(j(4).details[0].status,'编译错误')
   assert.equal(j(5).details[0].status,'超时')
   assert.ok(j(5).details[0].run.bytes>0)
   assert.equal(j(6).scores,null)
   assert.equal(j(6).state,'排队中')
   assert.ok(!(await post('judge/local/'+id,{job:j(1).id})).ok)
   assert.ok(!(await post('judge/local/'+id,{job:j(6).id,source:programs[0]})).ok)
   await page.locator('tr').filter({hasText:'合成样例5'}).locator('summary').click()
   await page.getByText('本机跳过 · 待人工',{exact:true}).waitFor()
   await page.evaluate(()=>window.scrollTo(0,0))
   await page.screenshot({path:join(out,'local.png'),fullPage:true,style:'main>p:first-child{display:none}'})
   await run(/完成 0 份，跳过 1 份/)
  }
  console.log(language,'参考验证、隔离执行、逐例判分通过')
 }
 const review=await get('exams/'+exam+'/review')
 assert.equal(review.papers[0].items[0].suggestion,'[500,null]')
 assert.ok(review.papers.every(p=>p.items.every(it=>it.grade.total===null)))
 const env=(await (await post('judge/environment/Python',{})).json()).environment
 const {id}=await (await post('judge',{exam,item:'Q01',config:{...config,image:undefined,environment:'f'.repeat(64)}})).json()
 const ref=(await get('judge/'+id)).jobs[0]
 const fault=await (await post('judge/local/'+id,{job:ref.id})).json()
 assert.equal(fault.state,'待重试')
 assert.equal((await get('judge/'+id)).jobs[0].scores,null)
 assert.ok(!(await post('judge/'+id,{op:'queue'})).ok)
 const bad=structuredClone(config)
 bad.cases[1].expected='-4'
 const next=await (await post('judge',{exam,item:'Q01',config:{...bad,image:undefined,environment:env}})).json()
 const task=(await get('judge/'+next.id)).jobs[0]
 assert.equal((await (await post('judge/local/'+next.id,{job:task.id})).json()).state,'验证失败')
 assert.ok(!(await post('judge/'+next.id,{op:'queue'})).ok)
 console.log('部分分、无输出、语法错误、输出后死循环、跳过未知源码、重放拒绝、环境错配和验证失败阻断通过')
}finally{
 if(browser)await browser.close()
 if(app)await app.stop()
 if(proc&&proc.exitCode===null){const end=once(proc,'exit');proc.kill();await end}
 clear(root)
}

import {strict as assert} from 'node:assert'
import {writeFileSync} from 'node:fs'
import {join} from 'node:path'
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {renameSync,cpSync,appendFileSync,copyFileSync,mkdirSync} from 'node:fs'
import {DatabaseSync} from 'node:sqlite'
import Zip from 'jszip'
import {readFileSync} from 'node:fs'
import {chromium} from 'playwright'
import {temp,clear,start,teacher,student,binary} from './fixture.mjs'

const standard=true
const root=temp(),data=join(root,'数据'),backup=join(root,'备份')
const api=(...args)=>app.admin(...args)
const library=()=>api('library')
const item={cells:['J01','Java','简答','请解释多态。','','','','','原始参考答案','10','原始解析'],enabled:true,update:false}
let app,browser,proc
try{
 app=await start(root,data,backup)
 await api('questions',item)
 const original=(await library()).bank[0].q
 const {id:paper}=await api('papers',{title:'Java 基础卷',items:[original]})
 const plan={paper_id:paper,title:'模拟一班期末',classes:['模拟一班'],minutes:45}
 const {id:old}=await api('exams',plan)
 const {id:draft}=await api('exams',{...plan,title:'待调整草稿'})
 for(const op of ['publish','start'])await api('exams/'+old+'/'+op,{})
 const headers={'content-type':'application/json'}
 const joinStudent=await fetch(student+'/api/join',{method:'POST',headers,body:JSON.stringify({exam_id:old,class_name:'模拟一班',student_no:'0001',name:'合成甲'})})
 headers.cookie=joinStudent.headers.get('set-cookie').split(';')[0]
 const attempt=async()=> (await fetch(student+'/api/attempt',{headers})).json()
 headers['x-session-tag']=(await attempt()).session_tag
 const submit=await fetch(student+'/api/submit',{method:'POST',headers,body:JSON.stringify({request_id:crypto.randomUUID(),base_revision:0,current_item_id:'Q01',changes:[{item_id:'Q01',value:'升级前答案<script>document.body.remove()</script>',flagged:false}]})})
 assert.equal(submit.status,200)
 const endpoint=standard?'/examzip':'/portable'
 for(const id of [old,draft])await assert.rejects(api('exams/'+id+endpoint,{}),/仅可打包/)
 await api('exams/'+old+'/end',{unsubmitted:0})
 const route='/admin/api/exams/'+old
 const report=()=>fetch(teacher+route+'/review').then(r=>r.json())
 const collection=()=>fetch(teacher+route+'/collection').then(r=>r.json())
 const initial=await collection()
 for(const url of [route+'/review',route+'/export','/admin/api/judge'])assert.equal((await fetch(teacher+url)).status,404)
 const early=standard?await api('exams/'+old+'/examzip',{}):null
 browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
 const t=await browser.newPage({viewport:{width:1366,height:768}})
 t.setDefaultTimeout(8000)
 t.on('dialog',d=>d.accept())
 const click=name=>t.getByRole('button',{name,exact:true}).click()
 await t.goto(teacher)
 await click('收卷与导出')
 const download=t.waitForEvent('download')
 await t.getByRole('link',{name:'下载全场答卷 ZIP'}).click()
 const file=join(root,'外部介质.zip')
 assert.equal((await download).suggestedFilename(),'模拟一班期末_学生答卷.zip')
 await (await download).saveAs(file)
 assert.equal(await t.getByRole('link',{name:'成绩与评分明细 XLSX'}).count(),0)
 const response=t.waitForResponse(r=>r.url().endsWith(endpoint))
 await click(standard?'导出 ExamJudge 考试包':'生成单场阅卷包')
 const result=await (await response).json()
 assert.ok(result.target,JSON.stringify(result))
 const office=join(root,'办公室')
 if(standard){
  assert.ok(early.target.endsWith('模拟一班期末_离线评分.examzip'))
  assert.ok(result.target.endsWith('模拟一班期末_离线评分 (2).examzip'))
 }
 const archive=join(office,'模拟一班期末_离线评分 (2).examzip')
 if(standard){
  mkdirSync(office)
  copyFileSync(binary,join(office,'ExamJudge.exe'))
  copyFileSync(result.target,archive)
  await t.getByText(/考试包已校验并保存/).waitFor()
 }else cpSync(result.target,office,{recursive:true})
 assert.equal(early.manifest.snapshot.sha256,result.manifest.snapshot.sha256)
 // A different sitting with the same name must still have its own archive.
 const other=(await api('exams',plan)).id
 for(const op of ['publish','start'])await api('exams/'+other+'/'+op,{})
 const second=await fetch(student+'/api/join',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({exam_id:other,class_name:'模拟一班',student_no:'0002',name:'合成乙'})})
 assert.ok(second.ok)
 await api('exams/'+other+'/end',{unsubmitted:1})
 const another=await api('exams/'+other+'/examzip',{})
 assert.notEqual(another.manifest.snapshot.sha256,result.manifest.snapshot.sha256)
 const folder=standard?join(office,'ExamJudgeData',result.manifest.snapshot.sha256):office
 await t.goto('about:blank')
 await app.stop();app=null
 const offline=join(root,'离线机房')
 renameSync(data,offline)
 const zip=await Zip.loadAsync(readFileSync(file),{checkCRC32:true})
 const manifest=JSON.parse(await zip.file('模拟一班期末/manifest.json').async('string'))
 assert.equal(manifest.complete,true)
 assert.equal(manifest.submitted,1)
 assert.equal(manifest.questions,1)
 assert.equal(manifest.receipts[0].student_no,'0001')
 assert.match(await zip.file('模拟一班期末/收卷清单.txt').async('string'),/登记 1 人　已收 1 份/)
 const studentPath='模拟一班期末/模拟一班_Java 基础卷/0001_合成甲'
 assert.equal(manifest.receipts[0].directory,studentPath)
 const html=await zip.file(studentPath+'/个人试卷.html').async('string')
 assert.doesNotMatch(html,/原始参考答案|原始解析/)
 const personalPage=await browser.newPage()
 await personalPage.setContent(html)
 assert.equal(await personalPage.locator('script').count(),0)
 assert.equal(await personalPage.locator('.answer').innerText(),'升级前答案<script>document.body.remove()</script>')
 assert.match(await personalPage.locator('article').innerText(),/请解释多态/)
 await personalPage.close()
 const dir=studentPath+'/Q01/'
 assert.equal(await zip.file(dir+'answer.txt').async('string'),'升级前答案<script>document.body.remove()</script>')
 const answer=JSON.parse(await zip.file(dir+'result.json').async('string'))
 assert.equal(answer.answered,true)
 assert.doesNotMatch(JSON.stringify(answer),/原始参考答案/)
 console.log('模拟机房离线，外部 ZIP 清单、回执、答案、CRC 和参考答案隔离通过')
 const launch=(quiet=false)=>{
  proc=spawn(join(office,standard?'ExamJudge.exe':'ExamReview.exe'),standard?[archive]:[],{cwd:root,windowsHide:true})
  if(!quiet)proc.stderr.pipe(process.stderr)
  return proc
 }
 const open=async()=>{
  launch()
  await Promise.race([once(proc.stdout,'data',{signal:AbortSignal.timeout(12000)}),once(proc,'exit').then(()=>{throw Error('启动失败')})])
 }
 const stop=async()=>{if(proc&&proc.exitCode===null&&proc.signalCode===null){const done=once(proc,'exit');proc.kill();await done}}

 const rejectLaunch=async reason=>{
  launch(true)
  let stderr=''
  proc.stderr.on('data',d=>stderr+=d)
  assert.notEqual((await once(proc,'close',{signal:AbortSignal.timeout(10000)}))[0],0)
  assert.match(stderr,reason)
 }
 if(standard){
  const z=await Zip.loadAsync(readFileSync(archive),{checkCRC32:true})
  assert.deepEqual(Object.keys(z.files).sort(),['manifest.json','review.db'])
  const original=await z.file('manifest.json').async('string')
  const m=JSON.parse(original)
  const fail=async reason=>{
   writeFileSync(archive,await z.generateAsync({type:'nodebuffer'}))
   await rejectLaunch(reason)
  }
  z.file('manifest.json',JSON.stringify({...m,version:999}))
  await fail(/版本不兼容/)
  m.exam.questions++
  z.file('manifest.json',JSON.stringify(m))
  await fail(/场次清单/)
  z.file('manifest.json',original)
  const raw=await z.file('review.db').async('nodebuffer')
  raw[100]^=1
  z.file('review.db',raw)
  await fail(/SHA-256/)
  z.file('extra.exe','unexpected')
  await fail(/恰好包含/)
  copyFileSync(result.target,archive)
 }else{
  appendFileSync(join(office,'review.db'),'corrupt')
  await rejectLaunch(/SHA-256/)
  copyFileSync(join(result.target,'review.db'),join(office,'review.db'))
 }
 await open()
 const source=await report()
 assert.equal(source.papers[0].items[0].grade.status,'待阅')
 assert.equal(source.papers[0].total,null)
 assert.equal(result.manifest.snapshot.counts.grades,0)
 await assert.rejects(fetch(student+'/api/status'))
 assert.equal((await fetch(teacher+'/admin/api/library')).status,404)
 assert.equal((await fetch(teacher+'/admin/api/judge')).status,standard?200:404)
 const db=new DatabaseSync(join(folder,'work','exam.db'),{readOnly:true})
 try{
  for(const table of ['questions','rosters','mutations','takeovers','exams'])
   assert.equal(db.prepare('SELECT count(*) n FROM '+table).get().n,table==='exams'?1:0)
 }finally{db.close()}
 await t.goto(teacher)
 await t.getByLabel('评语').fill('机房初评')
 await click('标记复核')
 await t.getByText('已保存 · 需复核').waitFor()
 await t.locator('.progress summary').click()
 await click('查看复核 (1)')
 assert.equal(await t.getByLabel('评语').inputValue(),'机房初评')
 mkdirSync('target/portable',{recursive:true})
 await t.screenshot({path:'target/portable/review.png'})
 await t.getByLabel('评语').fill('办公室已修改')
 await click('保存草稿')
 await t.getByText('已保存 · 草稿').waitFor()
 await t.goto('about:blank')
 await stop();await open()
 const saved=await report()
 assert.equal(saved.papers[0].items[0].grade.comment,'办公室已修改')
 assert.equal(saved.papers[0].items[0].value,source.papers[0].items[0].value)
 for(const file of ['archive','export'])assert.equal((await fetch(teacher+route+'/'+file)).status,409)
 await t.goto(teacher)
 await t.getByPlaceholder('待阅',{exact:true}).fill('8.5')
 await click('确认并下一份')
 await t.getByText('已保存 · 已确认').waitFor()
 assert.equal((await report()).papers[0].total,850)
 await t.getByPlaceholder('待阅',{exact:true}).fill('9')
 await t.getByLabel('修改原因（必填）').fill('复核后补分')
 await click('确认并下一份')
 await t.getByText('已保存 · 已确认').waitFor()
 const sheet=t.waitForEvent('download')
 await t.getByRole('link',{name:'成绩与评分明细 XLSX'}).click()
 assert.equal((await sheet).suggestedFilename(),'模拟一班期末_成绩明细.xlsx')
 const finished=await report()
 assert.equal(finished.papers[0].total,900)
 assert.match(JSON.stringify(finished.events),/复核后补分/)
 const backupPost=async(path,body)=>{
  const {csrf}=await (await fetch(teacher+'/admin/api/status')).json()
  const r=await fetch(teacher+'/admin/api/backups'+path,{method:'POST',headers:{'content-type':'application/json','x-csrf-token':csrf},body:JSON.stringify(body)})
  assert.ok(r.ok)
  return r.json()
 }
 const snap=await backupPost('',{})
 const {target}=await backupPost('/restore',{file:snap.file})
 await t.goto('about:blank')
 await stop()
 renameSync(join(folder,'work'),join(office,'保留原库'))
 await rejectLaunch(/工作库缺失/)
 renameSync(target,join(folder,'work'))
 await open()
 assert.deepEqual(await report(),finished)
 await stop()
 if(standard){
  const errors=[]
  t.on('pageerror',e=>errors.push(e.message))
  const startStudio=async(empty=false)=>{
   proc=spawn(join(office,'ExamJudge.exe'),[],{cwd:root,windowsHide:true})
   proc.stderr.pipe(process.stderr)
   await Promise.race([once(proc.stdout,'data',{signal:AbortSignal.timeout(10000)}),once(proc,'exit').then(()=>{throw Error('阅卷中心启动失败')})])
   await t.goto(teacher)
   if(empty)await t.getByText('导入第一场考试').waitFor()
   else await t.locator('.record').first().waitFor()
  }
  renameSync(folder,join(office,'先前的档案'))
  await startStudio(true)
  await t.locator('input[type=file]').setInputFiles({name:'坏文件.examzip',mimeType:'application/zip',buffer:Buffer.from('broken')})
  await t.getByRole('alert').filter({hasText:'无法校验考试包'}).waitFor()
  assert.equal((await (await fetch(teacher+'/studio/list')).json()).rows.length,0)
  renameSync(join(office,'先前的档案'),folder)
  await click('刷新进度')
  await t.locator('.record').first().waitFor()
  assert.equal(await t.locator('.record').count(),1)
  assert.equal((await fetch(teacher+'/studio/preview',{method:'POST'})).status,403)
  const selectFile=async file=>{
   // 返回档案时会异步刷新，直接设置隐藏输入会绕过按钮的禁用状态。
   await t.locator('button:enabled').filter({hasText:'选择考试包'}).waitFor()
   await t.locator('input[type=file]').setInputFiles(file)
   await t.getByRole('dialog',{name:'考试包预览'}).waitFor()
  }
  await selectFile(early.target)
  await click('打开已有档案')
  await t.getByLabel('评语').waitFor()
  assert.equal(await t.getByPlaceholder('待阅',{exact:true}).inputValue(),'9')
  await click('考试档案')
  await selectFile(another.target)
  await click('取消')
  await t.getByRole('dialog').waitFor({state:'hidden'})
  assert.equal((await (await fetch(teacher+'/studio/list')).json()).rows.length,1)
  await selectFile(another.target)
  await t.screenshot({path:'target/portable/preview.png'})
  await click('确认导入')
  await t.getByLabel('评语').waitFor()
  assert.equal(await t.getByLabel('评语').inputValue(),'')
  await t.getByLabel('评语').fill('另一份档案')
  await click('保存草稿')
  await t.getByText('已保存 · 草稿').waitFor()
  await t.getByLabel('评语').fill('未提交改动')
  await click('考试档案')
  await click('取消切换')
  assert.equal(await t.getByLabel('评语').inputValue(),'未提交改动')
  await t.getByLabel('评语').fill('另一份档案')
  await click('备份')
  await click('立即备份')
  await t.getByText(/备份完成/).waitFor()
  await click('考试档案')
  await t.locator('.record').nth(1).waitFor()
  await t.getByText('正在读取档案…').waitFor({state:'hidden'})
  await t.getByText(/草稿 1/).waitFor()
  await t.screenshot({path:'target/portable/home.png'})
  await t.getByLabel('档案进度').selectOption('完成')
  assert.equal(await t.locator('.record').count(),1)
  await click('查看成绩')
  await t.getByLabel('评语').waitFor()
  assert.equal(await t.getByLabel('评语').inputValue(),'办公室已修改')
  const link=await t.getByText('成绩与评分明细 XLSX').getAttribute('href')
  assert.equal((await fetch(teacher+link)).status,200)
  await click('环境检查')
  await click('检测工具版本')
  await t.locator('tbody tr').nth(6).waitFor({timeout:15000})
  await t.screenshot({path:'target/portable/environment.png'})
  await t.goto('about:blank')
  await stop()
  await startStudio()
  await t.locator('.record').nth(1).waitFor()
  assert.equal(await t.locator('.record').count(),2)
  await click('继续阅卷')
  await t.getByLabel('评语').waitFor()
  assert.equal(await t.getByLabel('评语').inputValue(),'另一份档案')
  assert.deepEqual(errors,[])
  await t.goto('about:blank')
  await stop()
  console.log('阅卷中心预览、取消、重复打开、同场不同档案隔离、进度筛选、备份、导出、环境检测和重启通过')
 }
 renameSync(offline,data)
 app=await start(root,data,backup)
 assert.deepEqual(await collection(),initial)
 console.log('打包限制、损坏拒绝、单场隔离、复核定位、跨目录续阅、重启、导出、确认评分、工作库缺失保护、备份恢复及原库独立性通过')
}finally{
 await browser?.close()
 if(proc&&proc.exitCode===null&&proc.signalCode===null){const done=once(proc,'exit');proc.kill();await done}
 await app?.stop();clear(root)
}

import {withJudge} from './fixture.mjs'
import {DatabaseSync} from 'node:sqlite'
import {join as joinPath} from 'node:path'
let pkg,batchPkg,batchExam
import {strict as assert} from 'node:assert'
import {createRequire} from 'node:module'
import {createHash} from 'node:crypto'
const require=createRequire(import.meta.url)
const {chromium}=require('playwright')
const Zip=require('jszip')
let exam,manual,automatic,paperId
const headers={'content-type':'application/json'}
const source='\t// 中文\n\ncontract Student {}\n'
const privateTest="const teacherOnly: string = '秘密测试';\nthrow new Error(teacherOnly)"
const delta=(files,active='f3')=>({kind:'project',active_file_id:active,open_file_ids:['f1','f3','f4','f5'],files:Object.entries(files).map(([file_id,source])=>({file_id,source}))})
const stamp=(rev,answers)=>({request_id:crypto.randomUUID(),base_revision:rev,current_item_id:'Q01',changes:Object.entries(answers).map(([item_id,value])=>({item_id,value,flagged:false}))})
export async function marking({admin,student,db,round,info}){
 const base=admin+'/admin/api/'
 const teacher=(path,body,method=body?'POST':'GET')=>fetch(base+path,{method,headers:{...headers,'x-csrf-token':info.csrf},body:JSON.stringify(body)})
 async function ok(r){
  const res=await r,body=await res.text()
  assert.ok(res.ok,body.slice(0,300))
  return JSON.parse(body)
 }
 const read=who=>ok(fetch(student+'/api/attempt',{headers:who}))
 const post=(who,b,submit=false)=>fetch(student+(submit?'/api/submit':'/api/answers'),{method:submit?'POST':'PATCH',headers:who,body:JSON.stringify(b)})
 async function join(no){
  const r=await fetch(student+'/api/join',{method:'POST',headers,body:JSON.stringify({exam_id:exam,student_no:no,class_name:'模拟班',name:'测试'+no})})
  assert.ok(r.ok)
  const who={...headers,cookie:r.headers.get('set-cookie').split(';')[0]}
  const data=await read(who)
  who['x-session-tag']=data.session_tag
  return who
 }
 const zip=async url=>Zip.loadAsync(await (await teacher(url)).arrayBuffer())
 if(round){
  const r=await read(automatic)
  assert.equal(r.receipt.method,'到时收卷')
  const final=JSON.parse(db.prepare("SELECT value FROM snapshots WHERE item_id='Q01' AND attempt_id=(SELECT attempt_id FROM receipts WHERE number=?)").get(r.receipt.number).value)
  assert.equal(final.files.length,5)
  assert.equal(final.files[3].source,'offline')
  assert.equal(db.prepare('SELECT count(*) n FROM receipts WHERE attempt_id=?').get(manual).n,1)
  const archive=await zip('attempts/'+manual+'/archive')
  const root='001_测试001/Q01/'
  const files=Object.keys(archive.files).filter(x=>x.endsWith('.sol'))
  assert.equal(files.length,5)
  const text=await archive.file(root+'contracts/Student.sol').async('string')
  assert.equal(text,source)
  const meta=JSON.parse(await archive.file(root+'result.json').async('string'))
  assert.ok(!('notes' in meta || 'total_cents' in meta))
  assert.equal(JSON.parse(meta.value).files[2].digest,createHash('sha256').update(source).digest('hex'))
  assert.doesNotMatch(JSON.stringify(meta),/秘密|参考实现|测试002/)
  assert.ok(Object.keys(archive.files).every(k=>k.startsWith('001_测试001/')))
  const html=await archive.file('001_测试001/个人试卷.html').async('string')
  assert.match(html,/Student.sol/)
  assert.match(html,/n &gt; 0/)
  assert.doesNotMatch(html,/秘密|参考实现|测试002/)
  assert.equal((await teacher('exams/'+exam+'/export')).status,404)
  assert.equal(db.prepare('SELECT count(*) n FROM grades').get().n,0)
  pkg=await ok(teacher('exams/'+exam+'/examzip',{}))
  batchPkg=await ok(teacher('exams/'+batchExam+'/examzip',{}))
  console.log('停机补收、多文件快照和无成绩原始答卷通过')
  return
 }
 const files=['Base','Interface','Student','Task','Reward'].map((x,i)=>({path:'contracts/'+x+'.sol',source:(i===2?'import "./Base.sol";\n':'')+'contract '+x+' {}',editable:i>1,default_open:i===2}))
 const rubric=[2,3,5].map((p,i)=>({name:'评分'+i,points:p*100,guide:'秘密给分',public:false}))
 const coding={mode:'多文件项目',language:'Solidity',version:'0.8.20',rubric,files}
 const workbook=await zip('templates/questions')
 const tabs=[
  [['XLS01','链','编程','导入测试','','','','','教师答案','10','','多文件项目','Solidity','0.8.20']],
  rubric.map((r,i)=>['XLS01','R'+i,r.name,r.points/100,r.guide,'人工']),
  files.map(f=>['XLS01',f.path,f.editable?'可编辑':'只读',f.source,f.default_open?'是':'否'])
 ]
 if(!process.env.EXAMPLATE_PREVIOUS)tabs.push([['XLS01','Student','0.8.20','Student.test.ts','R0,R1,R2',privateTest]])
 for(const [i,rows] of tabs.entries()){
  const name='xl/worksheets/sheet'+(i+1)+'.xml'
  const xml=await workbook.file(name).async('string')
  const extra=rows.map((row,n)=>'<row r="'+(n+2)+'">'+row.map((v,j)=>'<c r="'+String.fromCharCode(65+j)+(n+2)+'" t="inlineStr"><is><t>'+v+'</t></is></c>').join('')+'</row>').join('')
  workbook.file(name,xml.replace('</sheetData>',extra+'</sheetData>'))
 }
 const bytes=await workbook.generateAsync({type:'nodebuffer'})
 const upload=step=>ok(fetch(base+'imports/'+step+'/questions',{method:'POST',headers:{'x-csrf-token':info.csrf},body:bytes}))
 const result=await upload('preview')
 assert.deepEqual(result.errors,[])
 assert.equal(result.rows[0].coding.files.length,5)
 assert.equal(result.rows[0].coding.rubric.length,3)
 if(!process.env.EXAMPLATE_PREVIOUS){
  assert.equal(result.rows[0].coding.contract_test.source,privateTest)
  coding.contract_test=result.rows[0].coding.contract_test
 }
 await upload('confirm')
 console.log('代码题模板、评分项和项目文件 XLSX 预览及导入通过')
 const entry=(code,config)=>({cells:[code,'链','编程','项目练习','','','','','参考实现','10','秘密'],update:false,enabled:true,coding:config})
 const bad=structuredClone(coding)
 bad.files[1].path='../base.sol'
 assert.equal((await teacher('questions',entry('D0',bad))).status,422)
 await ok(teacher('questions',entry('D1',coding)))
 await ok(teacher('questions',{cells:['D2','链','多选','选择','a','b','c','d','A,C','2',''],update:false,enabled:true}))
 for(const [i,mode] of ['程序补全','程序改错','独立编程'].entries()){
  await ok(teacher('questions',entry('D'+(i+3),{language:'Java',mode,rubric,template:i===0?'if ({{blank_1}}) {}':'class Original {}'})))
 }
 const items=(await ok(teacher('library'))).bank.map(x=>x.q).filter(q=>q.code.startsWith('D')).sort((a,b)=>a.code.localeCompare(b.code))
 paperId=(await ok(teacher('papers',{title:'阅卷演练',items}))).id
 async function start(){
  const id=(await ok(teacher('exams',{title:'综合编程',paper_id:paperId,minutes:20,classes:['模拟班']}))).id
  await ok(teacher('exams/'+id+'/publish',{}))
  await ok(teacher('exams/'+id+'/start',{}))
  return id
 }
 exam=await start()
 let a=await join('001')
 const original=await read(a)
 manual=original.attempt.id
 assert.doesNotMatch(JSON.stringify(original),/秘密|参考实现/)
 assert.equal((await post(a,stamp(0,{Q01:delta({f1:'x',f3:'y'})}))).status,422)
 assert.equal((await read(a)).attempt.revision,0)
 const ack=await ok(post(a,stamp(0,{Q01:delta({f3:source,f4:'delete'}),Q02:['C','A'],Q03:{blank_1:'n > 0'},Q04:'改错',Q05:'\t// 中文\n'})))
 assert.deepEqual(ack.confirmed_files.Q01,['f3','f4'])
 db.prepare('UPDATE attempts SET heartbeat=unixepoch()-31 WHERE id=?').run(manual)
 a=await join('001')
 const restored=await read(a)
 assert.equal(restored.attempt.ends_at,original.attempt.ends_at)
 assert.equal(restored.attempt.current_item_id,'Q01')
 const value=id=>restored.answers.find(q=>q.item_id===id).value
 assert.equal(JSON.parse(value('Q03')).blank_1,'n > 0')
 assert.equal(value('Q04'),'改错')
 assert.equal(value('Q05'),'\t// 中文\n')
 assert.deepEqual(JSON.parse(value('Q01')).open_file_ids,['f1','f3','f4','f5'])
 assert.equal(JSON.parse(value('Q01')).active_file_id,'f3')
 assert.equal(JSON.parse(value('Q01')).files[0].source,source)
 const last=stamp(1,{Q01:delta({f4:'',f5:'final'},'f5')})
 const [r,replay]=await Promise.all([ok(post(a,last,true)),ok(post(a,last,true))])
 assert.deepEqual(r,replay)
 assert.deepEqual(await ok(post(a,last,true)),r)
 assert.equal((await post(a,stamp(2,{Q01:delta({f5:'no'})}))).status,403)
 assert.deepEqual(await read(a),r)
 const b=await join('002')
 await ok(post(b,stamp(0,{Q01:delta({f3:'other'}),Q02:['A']})))
 assert.equal((await teacher('exams/'+exam+'/end',{unsubmitted:0})).status,409)
 await ok(teacher('exams/'+exam+'/end',{unsubmitted:1}))
 assert.equal((await read(b)).receipt.method,'提前收卷')
 const lookup=await ok(fetch(student+'/api/receipt',{method:'POST',headers,body:JSON.stringify({exam_id:exam,name:'测试001',class_name:'模拟班',student_no:'001'})}))
 assert.deepEqual(lookup,r)
 assert.equal((await teacher('exams/'+exam+'/review')).status,404)
 assert.equal((await teacher('attempts/'+manual+'/grades',{},'PUT')).status,404)
 const old=exam
 exam=await start()
 batchExam=exam
 await browserTest(admin,student,exam,join,post,db)
 automatic=await join('004')
 await ok(post(automatic,stamp(0,{Q01:delta({f4:'offline'})})))
 exam=await start()
 const late=await join('005')
 db.prepare("UPDATE exams SET starts_at=unixepoch()-90,ends_at=unixepoch()-1 WHERE id=?").run(exam)
 assert.equal((await post(late,stamp(0,{Q05:'late'}))).status,403)
 for(let i=0;i<30&&!(await read(late)).receipt;i++)await new Promise(r=>setTimeout(r,100))
 assert.equal((await read(late)).receipt.method,'到时收卷')
 assert.ok(!(await read(automatic)).receipt)
 exam=old
}

async function browserTest(admin,student,id,join,post,db){
 const browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
 try{
 const page=await browser.newPage()
 const errors=[]
 for(const p of [page]){
  p.setDefaultTimeout(6500)
  p.on('pageerror',e=>errors.push(e.message))
  p.on('dialog',d=>d.accept())
  await p.route('**/*',r=>r.request().url().startsWith(student)?r.continue():r.abort())
 }
 await page.addInitScript(()=>{Date.now=()=>4102444800000})
 await page.goto(student)
 await page.getByLabel('考试场次').selectOption(String(id))
 await page.getByLabel('班级').selectOption('模拟班')
 await page.getByLabel('学号').fill('003')
 await page.getByLabel('姓名').fill('测试003')
 await page.getByText('确认进入或恢复').click()
 const code=page.locator('.monaco-editor .view-lines').first()
 await code.waitFor()
 await page.locator('.monaco-editor .view-line span[class^="mtk"]').first().waitFor()
 await page.waitForFunction(()=>new Set(Array.from(document.querySelectorAll('.view-line span[class^="mtk"]')).map(e=>e.className)).size>=3)
 await page.locator('aside button').first().click()
 await page.getByText('sol 只读',{exact:false}).waitFor()
 await page.locator('aside button').nth(2).click()
 await page.getByText('sol 可编辑',{exact:false}).waitFor()
 await code.click()
 await page.keyboard.press('Control+a')
 const delayed=Promise.withResolvers(),release=Promise.withResolvers()
 await page.route('**/api/answers',async route=>{
  const response=await route.fetch()
  delayed.resolve()
  await release.promise
  await route.fulfill({response})
 },{times:1})
 await page.keyboard.insertText('contract Demo {\n}')
 await Promise.race([delayed.promise,page.waitForTimeout(6000).then(()=>{throw Error('未触发保存')})])
 await page.locator('aside button').nth(4).click()
 await code.click()
 await page.keyboard.press('Control+a')
 await page.keyboard.press('Backspace')
 release.resolve()
 await page.getByText(/已保存到教师机/).waitFor()
 await page.context().setOffline(true)
 await page.locator('aside button').nth(3).click()
 await code.click()
 await page.keyboard.press('Control+a')
 await page.keyboard.insertText('contract Task2 {}')
 await page.getByText(/保存失败/).waitFor()
 await page.context().setOffline(false)
 await page.getByText(/已保存到教师机/).waitFor()
 await page.reload()
 await code.waitFor()
 await code.getByText('Task2',{exact:false}).first().waitFor()
 await page.locator('aside button').nth(2).click()
 await code.getByText('Demo',{exact:false}).first().waitFor()
 await page.context().setOffline(true)
 await page.getByRole('button',{name:'交卷',exact:true}).click()
 await page.getByText(/保存失败/).waitFor()
 assert.equal(await page.getByText('已交卷',{exact:true}).count(),0)
 await page.context().setOffline(false)
 await page.getByText('已交卷',{exact:true}).waitFor()
 await page.reload()
 await page.getByText('已交卷',{exact:true}).waitFor()
 for(const no of ['006','007']){
  const who=await join(no)
  assert.equal((await post(who,stamp(0,{Q01:delta({f3:'student'+no})}),true)).status,200)
 }
 const t=await browser.newPage()
 t.setDefaultTimeout(6000)
 t.on('pageerror',e=>errors.push(e.message))
 await t.goto(admin)
 await t.getByLabel('监考场次').selectOption(String(id))
 await t.getByLabel('监考班级').selectOption('模拟班')
 assert.equal(await t.locator('tbody tr').count(),3)
 assert.equal(await t.locator('tbody tr').filter({hasText:'主动交卷'}).count(),3)
 await t.getByText('题库',{exact:true}).click()
 await t.getByText('手工录题').click()
 await t.getByLabel('题号',{exact:true}).fill('WEB1')
 await t.getByLabel('课程',{exact:true}).fill('合约')
 await t.getByRole('combobox').first().selectOption('编程')
 await t.getByLabel('题干',{exact:true}).fill('五合约手工录题')
 await t.getByLabel(/使用代码模板/).check()
 await t.getByLabel('代码形式').selectOption('多文件项目')
 await t.getByText('载入五文件样例').click()
 await t.getByText('添加评分项').click()
 await t.getByLabel('评分项',{exact:true}).fill('实现')
 await t.getByLabel('满分',{exact:true}).fill('2')
 await t.getByText('保存题目').click()
 await t.getByText('五合约手工录题',{exact:true}).waitFor()
 await t.getByText('组卷',{exact:true}).click()
 await t.getByRole('row').filter({hasText:'五合约手工录题'}).getByText('选入').click()
 await t.getByText('学生视角预览').click()
 await t.locator('aside button').nth(1).click()
 await t.locator('.codebox .view-lines').first().waitFor()
 console.log('监考筛选、五文件样例手工录题与教师预览通过')

 assert.deepEqual(errors,[])
 console.log('浏览器离线编辑、只读切换、断网补传、恢复、交卷回执通过')
 }finally{await browser.close()}
}

export async function judge(binary,admin){
 await withJudge(binary,pkg,async info=>{
 const teacher=(path,body,method='GET')=>fetch(admin+'/admin/api/'+path,{method,headers:{...headers,'x-csrf-token':info.csrf},body:JSON.stringify(body)})
 const ok=async r=>{const res=await r;assert.ok(res.ok);return res.json()}
 const review=()=>ok(teacher('exams/'+exam+'/review'))
 const report=await review()
 if(!process.env.EXAMPLATE_PREVIOUS){
  const test=JSON.parse(report.papers[0].items[0].private_json).coding.contract_test
  assert.equal(test.filename,'Student.test.ts')
  assert.equal(test.source,privateTest)
 }
 const first=report.papers[0],second=report.papers[1]
 assert.equal(first.total,null)
 assert.equal(first.items[1].grade.total,200)
 assert.equal(second.items[1].grade.total,0)
 assert.equal(JSON.parse(second.items[0].value).files[2].source,'other')
 assert.equal(JSON.parse(first.items[0].value).files[3].source,'')
 assert.equal(JSON.parse(first.items[0].value).files[4].source,'final')
 assert.equal(JSON.parse(first.items[2].value).blank_1,'n > 0')
 assert.equal(first.items[4].value,'\t// 中文\n')
 const mark={item_id:'Q01',version:0,status:'已确认',scores:[200,200,400],reason:'',comment:'=1+1',notes:[{file_id:'f3',line:2,text:'检查'}]}
 const write=m=>teacher('attempts/'+manual+'/grades',m,'PUT')
 assert.equal((await write({...mark,scores:[201,200,400]})).status,422)
 assert.equal((await write({...mark,scores:[null,200,400]})).status,422)
 assert.equal((await ok(write(mark))).total,800)
 assert.equal((await write(mark)).status,409)
 assert.equal((await write({...mark,version:1})).status,422)
 await ok(write({...mark,version:1,reason:'二次复核'}))
 assert.match(JSON.stringify((await review()).events),/二次复核/)
 console.log('主动交卷、重复重试、提前收卷、客观计分、三种代码题、评分版本与改分审计通过')

 const archive=await Zip.loadAsync(await (await teacher('attempts/'+manual+'/archive')).arrayBuffer())
 const meta=JSON.parse(await archive.file('001_测试001/Q01/result.json').async('string'))
 assert.equal(meta.notes[0].file_id,'f3')
 assert.equal(meta.total_cents,800)
 assert.equal((await teacher('exams/'+exam+'/export')).status,409)
 })
 await withJudge(binary,batchPkg,async info=>{
 const db=new DatabaseSync(joinPath(info.data_dir,'exam.db'))
 const browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
 try{
 const t=await browser.newPage()
 t.setDefaultTimeout(6000)
 await t.goto(admin)
 await t.getByText('阅卷',{exact:true}).click()
 await t.locator('.monaco-diff-editor').first().waitFor()
 await t.getByRole('button',{name:/Student.sol/}).click()
 await t.getByLabel('评语').fill('保留这条评语')
 await t.getByText('备份',{exact:true}).click()
 await t.getByText('取消切换').click()
 assert.equal(await t.getByLabel('评语').inputValue(),'保留这条评语')
 await t.getByLabel('当前文件行号').fill('2')
 await t.getByLabel('行批注').fill('原文件第二行')
 await t.getByRole('button',{name:/Task.sol/}).click()
 await t.getByText(/Student.sol L2 原文件第二行/).waitFor()
 await t.getByLabel(/评分0/).fill('2')
 await t.getByLabel(/评分1/).fill('2')
 await t.getByLabel(/评分2/).fill('4')
 db.exec("CREATE TRIGGER fail_grade BEFORE UPDATE ON grades BEGIN SELECT RAISE(ABORT,'disk'); END")
 await t.getByText('确认并下一份').click()
 await t.locator('.review p[role=alert]').waitFor()
 assert.equal(await t.getByLabel('当前学生').inputValue(),'0')
 assert.equal(await t.getByLabel(/评分2/).inputValue(),'4')
 db.exec('DROP TRIGGER fail_grade')
 await t.getByText('确认并下一份').click()
 await t.getByText(/已保存 · 已确认/).waitFor()
 await t.getByText('备份',{exact:true}).click()
 await t.getByText('阅卷',{exact:true}).click()
 await t.getByLabel('当前学生').waitFor()
 assert.equal(await t.getByLabel('当前学生').inputValue(),'1')
 const rival=await browser.newPage()
 await rival.goto(admin)
 await rival.getByText('阅卷',{exact:true}).click()
 await rival.getByLabel(/评分0/).fill('1')
 for(const i of [1,2]){
  await t.getByLabel(/评分0/).fill('2')
  await t.getByLabel(/评分1/).fill('2')
  await t.getByLabel(/评分2/).fill('4')
  const saved=t.waitForResponse(r=>r.url().endsWith('/grades')&&r.status()===200)
  await t.getByText('确认并下一份').click()
  await saved
  await t.getByText(/已保存 · 已确认/).waitFor()
 }
 await rival.getByText('标记复核').click()
 await rival.locator('.review p[role=alert]').waitFor({timeout:5000})
 assert.equal(await rival.getByLabel(/评分0/).inputValue(),'1')
 await t.getByLabel('当前学生').selectOption('0')
 await t.getByLabel(/修改原因/).fill('检查边界')
 await t.getByText('标记复核').click()
 await t.getByText(/已保存 · 需复核/).waitFor()
 await t.getByText('备份',{exact:true}).click()

 console.log('ExamJudge 写入失败恢复、连批、冲突与复核通过')
 }finally{db.close();await browser.close()}
 })
}

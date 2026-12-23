// npm run test:java-browser -- <Java workbook.xlsx> [--grade]
import assert from 'node:assert/strict'
import {copyFileSync,readFileSync} from 'node:fs'
import {join} from 'node:path'
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import JSZip from 'jszip'
import {chromium} from 'playwright'
import {binary,teacher,student,temp,start,clear} from './fixture.mjs'
const workbook=readFileSync(process.argv[2])
const root=temp(),api=teacher+'/admin/api/',json={'content-type':'application/json'}
async function ok(req){
 const r=await req,body=await r.text()
 assert.ok(r.ok,r.status+' '+body.slice(0,400))
 return JSON.parse(body)
}
let app,browser,proc
try{
 app=await start(root,join(root,'data'),join(root,'backup'))
 const {admin,info}=app
 const upload=(op,body)=>ok(fetch(api+'imports/'+op+'/questions',{method:'POST',headers:{'x-csrf-token':info.csrf},body}))

 const preview=await upload('preview',workbook)
 console.log('preview',preview.rows.length,preview.errors.slice(0,6))
 assert.equal(preview.errors.length,0)
 assert.equal(preview.rows.filter(x=>x.coding?.test_cases?.length===8).length,16)
 await upload('confirm',workbook)
 const refs=preview.rows.filter(x=>x.coding?.language==='Java').map(x=>x.cells)
 const items=(await admin('library')).bank.map(x=>x.q).filter(x=>refs.some(r=>r[0]===x.code)).sort((a,b)=>a.code.localeCompare(b.code))
 assert.equal(items.length,16)
 const paper=await admin('papers',{title:'Java浏览器整卷',items})
 const {id}=await admin('exams',{title:'Java浏览器',paper_id:paper.id,classes:['甲班','乙班'],minutes:30})
 for(const op of ['publish','start'])await admin('exams/'+id+'/'+op,{})
 {
  const res=await fetch(student+'/api/join',{method:'POST',headers:json,body:JSON.stringify({exam_id:id,student_no:'1000',name:'测试',class_name:'乙班'})})
  assert.ok(res.ok,await res.text())
  const headers={...json,cookie:res.headers.get('set-cookie').split(';')[0]}
  const a=await ok(fetch(student+'/api/attempt',{headers}))
  assert.doesNotMatch(JSON.stringify(a),/test_cases|contract_test|Square.test.js/)
  headers['x-session-tag']=a.session_tag

  const changes=a.items.map((it,k)=>({item_id:it.id,value:refs.find(r=>r[0]===items[k].code)[8],flagged:false}))
  assert.equal(a.self_test,false)
  assert.ok(a.items.every(it=>it.coding.samples.length===3))
  assert.equal((await fetch(student+'/api/self-test',{method:'POST',headers,body:JSON.stringify({item_id:changes[0].item_id,value:changes[0].value})})).status,404)
  browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
  const control=await browser.newPage()
  await control.goto(teacher)
  await control.getByRole('button',{name:'开启学生本地自测'}).click()
  await control.getByRole('button',{name:'关闭学生本地自测'}).waitFor()
  const ctx=await browser.newContext({serviceWorkers:'block'})
  const unexpected=[],assets=[]
  await ctx.route('**/*',route=>{
   const url=new URL(route.request().url())
   if(url.origin!==student||url.pathname==='/api/self-test'){
    unexpected.push(url.href)
    return route.abort()
   }
   if(/\.(wasm|bin)$/.test(url.pathname))assets.push(url.pathname)
   return route.continue()
  })
  await ctx.addCookies([{url:student,name:'exam_session',value:headers.cookie.split('=')[1]}])
  const page=await ctx.newPage()
  page.on('pageerror',err=>unexpected.push(err.message))
  await page.goto(student)
  const panel=page.getByTestId('self-test')
  const ready=async()=>{try{await panel.getByText('Java 本地环境已就绪').waitFor({timeout:15000})}catch(e){console.log((await page.locator('body').innerText()).slice(-650));throw e}}
  await ready()
  await page.locator('.monaco-editor .view-lines').first().waitFor()
  await ctx.setOffline(true)
  assert.equal(await page.evaluate(()=>fetch('/api/attempt',{cache:'no-store'}).then(()=>true,()=>false)),false)
  const run=async(source,want)=>{
   await page.locator('.monaco-editor .inputarea').first().focus()
   await page.keyboard.press('Control+a')
   await page.keyboard.insertText(source)
   const button=panel.getByRole('button',{name:'运行公开用例'})
   await button.click()
   await button.waitFor({timeout:45000})
   const result=await panel.innerText()
   assert.ok(result.includes(want),result.slice(0,600))
  }
  const main=body=>'public class Main {public static void main(String[] args){'+body+'}}'
  await run(main('int x=;'),'编译失败')
  await run(main('System.out.println(-999);'),'输出错误')
  for(const [k,change] of changes.entries()){
   if(k)await page.getByRole('button',{name:'下一题',exact:true}).click()
   await ready()
   await run(change.value,'通过 3 / 3')
   console.log('offline',items[k].code,'3/3')
  }
  await panel.getByRole('button',{name:'运行公开用例'}).click()
  await panel.getByRole('button',{name:'停止自测'}).click()
  await panel.getByText('已停止自测').waitFor()
  await run(main('throw new RuntimeException();'),'运行异常')
  await run(main('while(true){}'),'运行超时')
  await run(main('for(int i=0;i<70000;i++)System.out.print("X");'),'输出超限')
  await run(changes.at(-1).value,'通过 3 / 3')
  assert.equal(assets.length,3)
  assert.deepEqual(unexpected,[])
  await browser.close();browser=null
  console.log('Offline compiler, errors, limits and recovery passed')
  if(process.argv.includes('--grade')){
  await ok(fetch(student+'/api/submit',{method:'POST',headers,body:JSON.stringify({current_item_id:changes[0].item_id,changes,base_revision:0,request_id:crypto.randomUUID()})}))
  }
 }
 if(process.argv.includes('--grade')){
 await admin('exams/'+id+'/end',{unsubmitted:0})
 const raw=await JSZip.loadAsync(await (await fetch(api+'exams/'+id+'/archive')).arrayBuffer())
 for(const f of Object.values(raw.files))if(!f.dir)assert.doesNotMatch(await f.async('string'),/test_cases|contract_test|Square.test.js/)
 const pkg=await admin('exams/'+id+'/examzip',{})
 await app.stop();app=null
 const exe=join(root,'ExamJudge.exe')
 copyFileSync(binary,exe)
 proc=spawn(exe,[pkg.target],{cwd:root,windowsHide:true,env:{...process.env,DEEPSEEK_API_KEY:''}})
 proc.stderr.pipe(process.stderr)
 await once(proc.stdout,'data',{signal:AbortSignal.timeout(12000)})
 browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
 const page=await browser.newPage()
 page.on('response',async r=>{
  if(r.url().includes('/judge/local/'))console.log('job',r.status())
 })
 await page.goto(teacher)
 await page.getByRole('button',{name:'判题',exact:true}).click()
 const panel=page.getByTestId('exam-batch')
 await panel.getByRole('button',{name:'一键判全部编程题'}).click()
 await page.locator('[role=status]').filter({hasText:'整卷判题结束'}).waitFor({timeout:600000})
 await panel.getByRole('button',{name:'一键判全部编程题'}).waitFor()
 await page.waitForSelector('[data-testid=exam-batch] nav:first-child button:enabled')
 console.log((await panel.innerText()).slice(0,700))
 const {papers}=await ok(fetch(api+'exams/'+id+'/review'))

 console.log(items.map((x,i)=>[x.code,papers[0].items[i].grade.total]))
 assert.ok(papers[0].items.every(i=>i.grade.total===2000))
 const {versions}=await ok(fetch(api+'judge'))
 assert.equal(versions.length,16)
 for(const [v,,item] of versions){
 const {jobs}=await ok(fetch(api+'judge/'+v))
 assert.deepEqual(jobs[0]?.details?.map(x=>x.status),Array(8).fill('通过'),item)
 }
 }
}finally{
 await browser?.close()
 if(proc&&proc.exitCode===null){const exited=once(proc,'exit');proc.kill();await exited}
 await app?.stop();clear(root)
}

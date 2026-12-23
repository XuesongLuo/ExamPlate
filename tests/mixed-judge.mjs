// Exercise the actual template, private archive, browser batch and isolated toolchains.
import assert from 'node:assert/strict'
import {copyFileSync,writeFileSync} from 'node:fs'
import {join} from 'node:path'
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import JSZip from 'jszip'
import {chromium} from 'playwright'
import {binary,teacher,student,temp,start,clear,cleanJudgeEnv} from './fixture.mjs'
const root=temp(),api=teacher+'/admin/api/',json={'content-type':'application/json'}
async function ok(req){
 const r=await req,body=await r.text()
 assert.ok(r.ok,r.status+' '+body.slice(0,400))
 return JSON.parse(body)
}
const languages=['Python','Java','C','C++','Solidity']
const programs=[
 'n=int(input())\nprint(EXPR)',
 'public class Main {public static void main(String[] args){int n=new java.util.Scanner(System.in).nextInt(); System.out.println(EXPR);}}',
 '#include <stdio.h>\nint main(void){int n;if(scanf("%d",&n)!=1)return 1;printf("%d\\n",EXPR);return 0;}',
 '#include <iostream>\nint main(){int n;std::cin>>n;std::cout<<EXPR<<std::endl;}',
 'pragma solidity ^0.8.20; contract Square {function square(int n) external pure returns(int){return EXPR;}}'
]
const scripts="const {ethers}=require('hardhat');let c;beforeEach(async()=>{c=await ethers.deployContract('Square')});it('R1',async()=>{expect(await c.square(2)).to.equal(4n);expect(await c.square(0)).to.equal(0n)});it('R2',async()=>{expect(await c.square(-1)).to.equal(1n)})"
const selfTest=process.argv.includes('--self-test')
const offline=process.argv.includes('--offline')
const tabs=[[],[],[],[],[],[]]
for(const [i,language] of languages.entries()){
 const id='MIX0'+i
 tabs[0].push([id,'程序设计','编程',i===4?'编写 Square 合约的 square(int) 函数，返回输入的平方。':'输入一个绝对值不超过 100 的整数，输出它的平方。','','','','',programs[i].replace('EXPR','n*n'),'5','',['程序补全','程序改错','独立编程','独立编程','独立编程'][i],language,['3','17','C17','C++17','0.8.30'][i],i<2?programs[i].replace('EXPR',i?'n-1':'{{blank_1}}'):''])
 tabs[1].push([id,'R1','正数和零','2','基本运算','测试'],[id,'R2','负数','3','负数处理','测试'])
 if(i===4){
  tabs[3].push([id,'Square','0.8.30','Square.test.js','R1,R2',scripts])
 }else{
  tabs[4].push([id,'R1','2\n','4','1'],[id,'R1','0','0','1'],[id,'R2','-1','1',selfTest?'0.5':'3'])
  if(selfTest){
   for(let n=2;n<=6;n++)tabs[4].push([id,'R2',String(-n),String(n*n),'0.5'])
   for(let n=3;n<=5;n++)tabs[5].push([id,String(n),String(n*n)])
  }
 }
}
const xml=v=>String(v).replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;')
let app,browser,proc
try{
 app=await start(root,join(root,'data'),join(root,'backup'),{offline})
 const {admin,info}=app
 const template=await (await fetch(api+'templates/questions')).arrayBuffer()
 async function book(rows){
  const zip=await JSZip.loadAsync(template)
  for(const [i,tab] of rows.entries()){
   const path='xl/worksheets/sheet'+(i+1)+'.xml'
   const sheet=await zip.file(path).async('string')
   const content=tab.map((r,n)=>'<row r="'+(n+2)+'">'+r.map((v,j)=>'<c r="'+String.fromCharCode(65+j)+(n+2)+'" t="inlineStr"><is><t xml:space="preserve">'+xml(v)+'</t></is></c>').join('')+'</row>').join('')
   zip.file(path,sheet.replace('</sheetData>',content+'</sheetData>').replace(/<dimension ref="A1:(\w)1"/,'<dimension ref="A1:$1'+(tab.length+1)+'"'))
  }
  return zip.generateAsync({type:'nodebuffer',compression:'DEFLATE'})
 }
 const upload=(op,body)=>ok(fetch(api+'imports/'+op+'/questions',{method:'POST',headers:{'x-csrf-token':info.csrf},body}))
 const invalid=structuredClone(tabs)
 invalid[4][0][4]='3'
 assert.ok((await upload('preview',await book(invalid))).errors.length)
 if(selfTest){
  const contract=await JSZip.loadAsync(await (await fetch(api+'templates/solidity')).arrayBuffer())
  const metadata=await contract.file('xl/workbook.xml').async('string')
  assert.deepEqual([...metadata.matchAll(/<sheet name="([^"]+)"/g)].map(m=>m[1]),['试题','评分项','项目文件','合约测试'])
  const noScript=structuredClone(tabs)
  noScript[3]=[]
  assert.match((await upload('preview',await book(noScript))).errors.join(),/合约测试/)
  const missing=structuredClone(tabs)
  missing[5].pop()
  assert.ok((await upload('preview',await book(missing))).errors.length)
  const repeated=structuredClone(tabs)
  repeated[5][0][1]='2'
  assert.ok((await upload('preview',await book(repeated))).errors.length)
 }
 const workbook=await book(tabs)
 const preview=await upload('preview',workbook)
 assert.deepEqual(preview.errors,[])
 assert.equal(preview.rows[0].coding.test_cases[0].input,'2\n')
 await upload('confirm',workbook)
 if(process.argv.includes('--example'))writeFileSync('target/五语言判题示例.xlsx',workbook)
 const items=(await admin('library')).bank.map(x=>x.q).sort((a,b)=>a.code.localeCompare(b.code))
 items[0].points=601
 const paper=await admin('papers',{title:'五语言整卷',items})
 const {id}=await admin('exams',{title:'五语言',paper_id:paper.id,classes:['甲班','乙班'],minutes:30})
 for(const op of ['publish','start'])await admin('exams/'+id+'/'+op,{})
 for(const [i,expr] of ['(n)*(n)','n+n','n+','runtime'].entries()){
  const res=await fetch(student+'/api/join',{method:'POST',headers:json,body:JSON.stringify({exam_id:id,student_no:'100'+i,name:'测试'+i,class_name:i?'甲班':'乙班'})})
  assert.ok(res.ok,await res.text())
  const headers={...json,cookie:res.headers.get('set-cookie').split(';')[0]}
  const a=await ok(fetch(student+'/api/attempt',{headers}))
  assert.doesNotMatch(JSON.stringify(a),/test_cases|contract_test|Square.test.js/)
  headers['x-session-tag']=a.session_tag
  const trial=(item_id,value,extra={})=>fetch(student+'/api/self-test',{method:'POST',headers,body:JSON.stringify({item_id,value,...extra})})
  if(selfTest&&i===0){
   assert.doesNotMatch(JSON.stringify(a),/sample_script|Public.test.js|require\('hardhat'\)/)
   assert.equal(a.self_test,false)
   browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
   const control=await browser.newPage()
   await control.goto(teacher)
   await control.getByRole('button',{name:'开启学生本地自测'}).click()
   await control.getByRole('button',{name:'关闭学生本地自测'}).waitFor()
   for(const [k,it] of a.items.entries()){
    assert.equal(it.coding.samples?.length,k===4?undefined:3)
    assert.equal((await trial(it.id,programs[k])).status,404)
   }
   const ctx=await browser.newContext({serviceWorkers:'block'})
   const unexpected=[],assets=[]
   await ctx.route('**/*',route=>{
    const url=new URL(route.request().url())
    if(url.origin!==student||url.pathname==='/api/self-test'){
     unexpected.push(url.href)
     return route.abort()
    }
    if(/\.(wasm|bin|gz)$/.test(url.pathname))assets.push(url.pathname)
    return route.continue()
   })
   await ctx.addCookies([{url:student,name:'exam_session',value:headers.cookie.split('=')[1]}])
   const learner=await ctx.newPage()
   learner.on('pageerror',e=>unexpected.push(e.message))
   await learner.goto(student)
   const panel=learner.getByTestId('self-test')
   const move=name=>learner.getByRole('button',{name,exact:true}).click()
   async function ready(k){
    await panel.getByText(languages[k]+' 本地环境已就绪',{exact:true}).waitFor({timeout:20000}).catch(async e=>{console.log(await panel.innerText(),assets,unexpected);throw e})
    if(k)await learner.locator('.monaco-editor .inputarea').first().waitFor({state:'attached'})
   }
   for(let k=0;k<4;k++){
    await ready(k)
    await move('下一题')
   }
   await panel.waitFor({state:'detached'})
   await learner.waitForFunction(()=>performance.getEntriesByType('resource').some(r=>r.name.includes('/assets/solidity-')))
   await ctx.setOffline(true)
   assert.equal(await learner.evaluate(()=>fetch('/api/attempt',{cache:'no-store'}).then(()=>true,()=>false)),false)
   for(let k=3;k>=0;k--){
    await move('上一题')
    await ready(k)
    const run=async(expr,expected,source=programs[k].replace('EXPR',expr))=>{
     if(!k)await learner.locator('textarea').first().fill(expr)
     else{
      await learner.locator('.monaco-editor .inputarea').first().focus()
      await learner.keyboard.press('Control+a')
      await learner.keyboard.insertText(source)
     }
     const button=panel.getByRole('button',{name:'运行公开用例'})
     await button.click()
     await button.waitFor({timeout:50000})
     const result=await panel.innerText()
     assert.ok(result.includes(expected),languages[k]+' '+result.slice(0,700))
    }
    await run('n+',k?'编译失败':'SyntaxError')
    await run('n+n','输出错误')
    if(k===3)await run('','通过 3 / 3','#include <iostream>\n#include <vector>\n#include <algorithm>\nint main(){int n; std::cin>>n; std::vector<int> v{n*n,0};std::sort(v.begin(),v.end());std::cout<<v.back();}')
    if(k===2)await run('','输出超限','#include <stdio.h>\nint main(){for(int i=0;i<70000;i++) putchar(65);}')
    if(!k){
     await run('__import__("math").prod([n,n])','通过 3 / 3')
     await run('1/0','ZeroDivisionError')
     await run('sum(iter(int,1))','运行超时')
    }
    await run('n*n','通过 3 / 3')
    console.log(languages[k],'offline 3/3, diagnostics and retry passed')
   }
   assert.equal(assets.length,8)
   assert.deepEqual(unexpected,[])
   await learner.close()
   await browser.close();browser=null
   if(process.argv.includes("--browser-only"))break
  }
  const changes=a.items.slice(0,i===3?2:5).map((it,k)=>{
   const answer=i===3?(k?'n*n+0/n':"n*n if n else __import__('time').sleep(8)"):expr
   return {item_id:it.id,value:k?programs[k].replace('EXPR',answer):{blank_1:answer},flagged:false}
  })
  const revision=selfTest&&i===0?(await ok(fetch(student+'/api/attempt',{headers}))).attempt.revision:0
  await ok(fetch(student+'/api/submit',{method:'POST',headers,body:JSON.stringify({current_item_id:changes[0].item_id,changes,base_revision:revision,request_id:crypto.randomUUID()})}))
  if(selfTest&&i===0){
   assert.equal((await trial('Q01','{}')).status,404)
   await admin('self-test',false)
  }
 }
 if(!process.argv.includes('--browser-only')){
 await admin('exams/'+id+'/end',{unsubmitted:0})
 const raw=await JSZip.loadAsync(await (await fetch(api+'exams/'+id+'/archive')).arrayBuffer())
 for(const f of Object.values(raw.files))if(!f.dir)assert.doesNotMatch(await f.async('string'),/test_cases|contract_test|Square.test.js/)
 const pkg=await admin('exams/'+id+'/examzip',{})
 await app.stop();app=null
 const exe=offline?binary:join(root,'ExamJudge.exe')
 if(!offline)copyFileSync(binary,exe)
 proc=spawn(exe,[pkg.target],{cwd:root,windowsHide:true,env:offline?cleanJudgeEnv(root):{...process.env,DEEPSEEK_API_KEY:''}})
 proc.stderr.pipe(process.stderr)
 await once(proc.stdout,'data',{signal:AbortSignal.timeout(12000)})
 browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
 const page=await browser.newPage()
 page.on('response',async r=>{
  if(r.url().includes('/judge/local/'))console.log('job',await r.text())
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
 assert.equal(papers.length,4)
 for(const p of papers){
  const scores=p.items.map(t=>t.grade.total)
  console.log(p.student.student_no,scores)
  assert.deepEqual(scores,[[601,500,500,500,500],[240,200,200,200,200],[0,0,0,0,0],[481,400,null,null,null]][Number(p.student.student_no)-1000])
 }
 const {csrf}=await ok(fetch(api+'status'))
 const {versions}=await ok(fetch(api+'judge'))
 assert.equal(versions.length,5)
 for(const [v,,item,verified] of versions){
  assert.ok(verified)
  const {jobs,config}=await ok(fetch(api+'judge/'+v))
  if(selfTest)assert.ok(config.cases.length===(item==='Q05'?2:8)&&config.cases.every(c=>!c.public))
  if(item==='Q01'){
   config.cases[0].expected='伪造预期值'
   const invalid=await fetch(api+'judge',{method:'POST',headers:{...json,'x-csrf-token':csrf},body:JSON.stringify({exam:id,item,config})})
   assert.equal(invalid.status,422)
   assert.match(await invalid.text(),/冻结/)
  }
  assert.equal(jobs.length,['Q01','Q02'].includes(item)?5:4)
  if(jobs.length===5)assert.equal(jobs.find(j=>j.student==='1003').details[1].status,item==='Q01'?'超时':'运行异常')
  for(const j of jobs)assert.ok(j.details.every(d=>d.local&&(d.run?.isolated||d.status==='编译错误'&&j.details[0].build.isolated)))
 }
 assert.equal((await ok(fetch(api+'judge/batch/'+id))).filter(r=>r.eligible).length,12)
 console.log('Excel 导入、五语言整卷、隔离、缩放、部分得分、编译诊断和复核清单通过')
 }
}finally{
 await browser?.close()
 if(proc&&proc.exitCode===null){const exited=once(proc,'exit');proc.kill();await exited}
 await app?.stop();clear(root)
}

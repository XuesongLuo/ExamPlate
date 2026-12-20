import {strict as assert} from 'node:assert'
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {join} from 'node:path'
import {copyFileSync,readdirSync,mkdirSync,renameSync} from 'node:fs'
import {chromium} from 'playwright'
import {binary,temp,teacher,clear} from './fixture.mjs'

const root=temp(),exe=join(root,'ExamJudge.exe')
let proc,browser
try{
 copyFileSync(binary,exe)
 proc=spawn(exe,[],{cwd:root,env:{...process.env,EXAMJUDGE_SENTINEL:'private',TEMP:root,TMP:root},windowsHide:true})
 proc.stderr.pipe(process.stderr)
 await Promise.race([once(proc.stdout,'data',{signal:AbortSignal.timeout(12000)}),once(proc,'exit').then(()=>{throw Error('启动失败')})])
 const {csrf,studio}=await (await fetch(teacher+'/admin/api/status')).json()
 assert.ok(studio)
 const post=(id,key=csrf)=>fetch(teacher+'/studio/selftest/'+id,{method:'POST',headers:{'x-csrf-token':key},signal:AbortSignal.timeout(60000)})
 assert.equal((await post('python','invalid')).status,403)
 assert.ok(!(await post('unknown')).ok)
 const failed=[]
 const isolationOnly=process.argv.includes('--isolation-only')
 for(const lang of isolationOnly?['isolation']:['isolation','disk','python','java','c','cpp','solidity','limits']){
  const res=await post(lang)
  const r=await res.json()
  console.log(lang,r.status||r.message,r.build?.elapsed_ms,r.cases?.map(c=>[c.name,c.status,c.out.elapsed_ms,c.ok]))
  if(!r.passed){
   failed.push(lang)
   console.log(JSON.stringify(r).slice(0,1000))
   continue
  }
  if(lang==='disk'){
   console.log(r.checks)
   assert.equal(r.checks.length,4)
   assert.equal(r.checks[0].blocked,true)
   assert.equal(r.checks[1].extra,4096)
   assert.ok(r.checks.slice(1).every(c=>c.ok && c.bytes>=8192 && Number.isFinite(c.delay)))
   assert.ok(r.processes>=3)
   assert.ok(!readdirSync(root).some(f=>f.startsWith('ExamJudge-')))
   continue
  }
  if(lang!=='isolation'){
   const phases=[...(r.build?[r.build]:[]),...(r.link?[r.link]:[]),...r.cases.map(c=>c.out)]
   assert.ok(phases.length && phases.every(out=>out.isolated===true && out.processes>=1 && out.disk_samples>=2 && out.disk_error===null))
  }
  if(lang==='isolation'){
   console.log(r.checks)
   assert.equal(r.checks.length,13)
   for(const label of ['阅卷端口 8080','作业绑定失败','清理失败阻止'])assert.ok(r.checks.some(c=>c.name.startsWith(label)))
   assert.ok(r.checks.every(c=>c.ok))
   assert.ok(r.processes>=2)
  }else if(lang==='limits'){
   const row=name=>r.cases.find(c=>c.name===name).out
   for(const name of ['无输出超时','输出后不退出','子进程清理']){
    assert.equal(row(name).status,'运行超时')
    assert.ok(row(name).elapsed_ms>=1000)
   }
   assert.equal(row('输出后不退出').stdout.trim(),'5')
   assert.equal(row('输出过量').stdout.length,16384)
   assert.equal(row('空输出').stdout_bytes,0)
   assert.equal(row('非零退出').exit,7)
   assert.equal(r.cases.length,16)
   assert.equal(row('解释器权限').stdout.trim(),'5')
   assert.equal(row('持续打印').status,'输出超限')
   assert.equal(row('输入关闭').stdout.trim(),'0')
   assert.ok(row('延迟输出').elapsed_ms>=150)
   assert.equal(row('子进程清理').status,'运行超时')
   assert.ok(row('子进程清理').processes>=2)
   assert.match(row('语法错误').stderr,/SyntaxError/)
   assert.match(row('内存限制').stderr,/MemoryError/)
   assert.equal(row('内存限制').memory_mib,64)
   assert.equal(row('内存对照').memory_mib,512)
   assert.equal(row('内存对照').stdout.trim(),'100663296')
   assert.ok(row('子进程清理').processes>row('无输出超时').processes)
  }else{
   assert.equal(r.build.exit,0)
   if(r.link)assert.equal(r.link.exit,0)
   assert.equal(r.cases.length,lang==='solidity'?0:2)
   for(const c of r.cases)assert.equal(c.out.stdout.trim(),c.expected)
  }
  assert.ok(!readdirSync(root).some(f=>f.startsWith('ExamJudge-')))
 }
 assert.deepEqual(failed,[])
 if(!process.argv.includes('--api-only')){
  browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
  const t=await browser.newPage({viewport:{width:1366,height:900}})
  const click=name=>t.getByRole('button',{name,exact:true}).click()
  await t.goto(teacher)
  await click('环境检查')
  await click('联合隔离')
  await t.getByText('联合隔离 · 本机样例通过').waitFor()
  mkdirSync('target/engine',{recursive:true})
  await t.screenshot({path:'target/engine/isolation.png'})
  if(!isolationOnly){
  await click('磁盘保护')
  await t.getByText('磁盘保护 · 磁盘保护通过').waitFor()
  await t.getByText('超出 4096 字节',{exact:false}).waitFor()
  await t.screenshot({path:'target/engine/disk.png',fullPage:true})
  await click('Python')
  await t.getByText('Python · 编译与运行通过').waitFor()
  await t.getByText('已核验各阶段的容器身份与作业归属',{exact:false}).waitFor()
  await t.screenshot({path:'target/engine/language.png',fullPage:true})
  await click('异常与限额')
  await t.getByText('异常与限额 · 边界自检通过').waitFor({timeout:60000})
  mkdirSync('target/engine',{recursive:true})
  await t.screenshot({path:'target/engine/probes.png',fullPage:true})
  }
  await browser.close()
  browser=null
 }
 // Hold a synthetic file open outside the engine to exercise the actual session gate.
 const pending=post('isolation')
 const lock=spawn('powershell.exe',['-NoProfile','-NonInteractive','-Command',String.raw`
  $ErrorActionPreference='Stop'
  for($i=0;$i -lt 100;$i++){
   $dir=Get-ChildItem -LiteralPath $env:TEMP -Directory -Filter 'ExamJudge-*'|Select-Object -First 1
   if($dir){break}
   Start-Sleep -Milliseconds 30
  }
  if(!$dir){throw 'Missing temporary directory'}
  $file=[IO.File]::Open((Join-Path $dir.FullName 'held.tmp'),'CreateNew','Write','None')
  try{[Console]::WriteLine('locked');[Console]::ReadLine()|Out-Null}finally{$file.Dispose()}
 `],{env:{...process.env,TEMP:root},windowsHide:true})
 lock.stderr.pipe(process.stderr)
 const unlocked=once(lock,'exit')
 try{
  const [line]=await once(lock.stdout,'data',{signal:AbortSignal.timeout(10000)})
  assert.match(line.toString(),/locked/)
  const failedCleanup=await pending
  assert.ok(!failedCleanup.ok)
  assert.match((await failedCleanup.json()).message,/清理未确认/)
 }finally{
  lock.stdin.end('\n')
  await unlocked
 }
 const blocked=await post('python')
 assert.ok(!blocked.ok)
 assert.match((await blocked.json()).message,/上次清理未确认/)
 assert.equal((await fetch(teacher+'/studio/list')).status,200)
 console.log('真实文件锁触发清理失败，后续执行被拦截，档案查询可用')
 const stopped=once(proc,'exit')
 proc.kill()
 await stopped
 const leftovers=readdirSync(root).filter(f=>f.startsWith('ExamJudge-'))
 assert.equal(leftovers.length,1)
 assert.ok(readdirSync(join(root,leftovers[0])).includes('held.tmp'))
 renameSync(join(root,leftovers[0]),join(root,'prior-locked-fixture'))
 const env={SystemRoot:process.env.SystemRoot,PATH:join(process.env.SystemRoot,'System32'),TEMP:root,TMP:root}
 proc=spawn(exe,[],{cwd:root,env,windowsHide:true})
 await Promise.race([once(proc.stdout,'data',{signal:AbortSignal.timeout(10000)}),once(proc,'exit').then(()=>{throw Error('启动失败')})])
 const fresh=await (await fetch(teacher+'/admin/api/status')).json()
 const absent=await post('solidity',fresh.csrf)
 assert.ok(!absent.ok)
 assert.match((await absent.json()).message,/未找到 solc/)
 // The intentionally locked directory belongs to this fixture and is removed by clear(root).
 assert.ok(!readdirSync(root).some(f=>f.startsWith('ExamJudge-')))
 console.log('工具缺失提示及工作目录清理通过')
}finally{
 await browser?.close()
 if(proc&&proc.exitCode===null&&proc.signalCode===null){const done=once(proc,'exit');proc.kill();await done}
 clear(root)
}

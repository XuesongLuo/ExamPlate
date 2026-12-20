// Prepare snapshots in a disposable directory, then hide the installed toolchains.
import {strict as assert} from 'node:assert'
import {execFileSync,spawn} from 'node:child_process'
import {once} from 'node:events'
import {copyFileSync,renameSync,appendFileSync} from 'node:fs'
import {join} from 'node:path'
import {binary,teacher,temp,clear} from './fixture.mjs'

const root=temp(),exe=join(root,'ExamJudge.exe')
const tools=join(root,'离线 工具'),moved=join(root,'便携 工具')
let proc
try{
 copyFileSync(binary,exe)
 const host={...process.env}
 delete host.EXAMJUDGE_TOOLS
 for(const kind of ['python','java','msvc','solc','chain']){
  console.log(execFileSync(exe,['--prepare-tools',kind,tools],{env:host,encoding:'utf8'}))
 }
 renameSync(tools,moved)
 const {SystemRoot,COMPUTERNAME}=process.env
 const env={SystemRoot,COMPUTERNAME,TEMP:root,TMP:root,PATH:join(SystemRoot,'System32'),EXAMJUDGE_TOOLS:moved}
 proc=spawn(exe,[],{cwd:root,env,windowsHide:true})
 proc.stderr.pipe(process.stderr)
 await once(proc.stdout,'data',{signal:AbortSignal.timeout(15000)})
 const {csrf}=await (await fetch(teacher+'/admin/api/status')).json()
 const post=async path=>(await fetch(teacher+'/studio/'+path,{method:'POST',headers:{'x-csrf-token':csrf}})).json()
 const scan=await post('tools')
 assert.equal(scan.tools.filter(t=>t.result.version?.startsWith('便携')).length,7,JSON.stringify(scan))
 const run=async lang=>{
  const r=await post('selftest/'+lang)
  assert.ok(r.passed,JSON.stringify(r).slice(0,1600))
  assert.ok([r.build,...(r.link?[r.link]:[]),...r.cases.map(c=>c.out)].every(p=>p.isolated))
  console.log(lang,'隔离编译与运行通过')
 }
 for(const lang of ['python','java','c','cpp','solidity'])await run(lang)
 renameSync(join(moved,'java'),join(moved,'hidden'))
 assert.match((await post('selftest/java')).message,/缺少 java/)
 appendFileSync(join(moved,'msvc','cl.exe'),'changed')
 assert.match((await post('selftest/cpp')).message,/完整性核验失败/)
 await run('python')
 console.log('工具包移位、缺失、内容变化与其他语言不受影响通过')
}finally{
 if(proc&&proc.exitCode===null){const done=once(proc,'exit');proc.kill();await done}
 clear(root)
}

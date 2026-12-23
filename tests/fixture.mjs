import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {mkdtempSync,readdirSync,rmSync,rmdirSync,copyFileSync} from 'node:fs'
import {tmpdir} from 'node:os'
import {join,resolve,dirname} from 'node:path'
import {strict as assert} from 'node:assert'

export const binary=resolve(process.env.EXAMPLATE_BINARY||'target/x86_64-pc-windows-msvc/release/examplate.exe')
export const teacher='http://127.0.0.1:8080'
export const student='http://127.0.0.1:8081'
// Offline acceptance tests launch the extracted binary in place, from a different cwd.
export function cleanJudgeEnv(root){
 const {SystemRoot,COMPUTERNAME}=process.env
 return {SystemRoot,COMPUTERNAME,TEMP:root,TMP:root,PATH:join(SystemRoot,'System32')}
}
const roots=new Set()
export function temp(){
 const path=mkdtempSync(join(tmpdir(),'考试系统 临时验证-'))
 roots.add(path)
 return path
}
export function clear(dir){
 assert.ok(roots.has(dir)&&dirname(dir)===resolve(tmpdir()))
 function removeFiles(parent){
  for(const item of readdirSync(parent,{withFileTypes:true})){
   assert.ok(!item.isSymbolicLink())
   const file=join(parent,item.name)
   if(item.isDirectory())removeFiles(file)
   else rmSync(file)
  }
  rmdirSync(parent)
 }
 removeFiles(dir)
 roots.delete(dir)
}
export async function start(root,data,backup,{offline=false}={}){
 const exe=offline?join(dirname(binary),'ExamPlate.exe'):join(root,'考试系统.exe')
 if(!offline)copyFileSync(binary,exe)
 const env=cleanJudgeEnv(root)
 const proc=spawn(exe,[data,'127.0.0.1',backup],{cwd:root,windowsHide:true,env})
 const ended=once(proc,'exit')
 const stop=async()=>{if(proc.exitCode===null)proc.kill();await ended}
 proc.stderr.pipe(process.stderr)
 try{
  await Promise.race([once(proc.stdout,'data',{signal:AbortSignal.timeout(12000)}),ended.then(()=>{throw Error('未启动，请检查 8080/8081 是否空闲')})])
  const info=await (await fetch(teacher+'/admin/api/status')).json()
  assert.equal(info.data_dir,data)
  const admin=async(path,body)=>{
   const res=await fetch(teacher+'/admin/api/'+path,{method:body!==undefined?'POST':'GET',headers:{'Content-Type':'application/json','x-csrf-token':info.csrf},body:JSON.stringify(body)})
   const text=await res.text()
   if(!res.ok)throw Error(res.status+' '+text)
   return JSON.parse(text)
  }
  return {stop,admin,info,exe}
 }catch(e){await stop();throw e}
}
export async function register(no){
 const res=await fetch(student+'/api/join',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({class_name:'模拟一班',student_no:no,name:'模拟'+no})})
 assert.equal(res.status,200)
 const cookie=res.headers.get('set-cookie').split(';')[0]
 await res.json()
 const a=await (await fetch(student+'/api/attempt',{headers:{cookie}})).json()
 return {headers:{cookie,'content-type':'application/json','x-session-tag':a.session_tag},attempt:a.attempt}
}

// Launch the same executable under its ExamJudge name after the exam server exits.
export async function withJudge(exe,pkg,check){
 const root=temp()
 const path=join(root,'ExamJudge.exe')
 copyFileSync(exe,path)
 const proc=spawn(path,[pkg.target],{cwd:root,windowsHide:true})
 proc.stderr.pipe(process.stderr)
 const done=once(proc,'exit')
 try{
  await Promise.race([once(proc.stdout,'data',{signal:AbortSignal.timeout(12000)}),done.then(()=>{throw Error('ExamJudge 启动失败')})])
  const info=await (await fetch(teacher+'/admin/api/status')).json()
  assert.ok(info.exam_judge)
  await check(info)
 }finally{
  if(proc.exitCode===null)proc.kill()
  await done
  clear(root)
 }
}

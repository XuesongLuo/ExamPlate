import Compiler from './java/compiler?worker&inline'
import Execution from './java/execute?worker&inline'
import wasm from '@live-codes/java-wasm/dist/teavm/compiler.wasm?url'
import sdk from '@live-codes/java-wasm/dist/teavm/compile-classlib-teavm.bin?url'
import lib from '@live-codes/java-wasm/dist/teavm/runtime-classlib-teavm.bin?url'
import WasiWorker from './wasi?worker&inline'
import py from '../node_modules/@runno/sandbox/dist/langs/python-3.11.3.wasm?url'
import pyLib from '../node_modules/@runno/sandbox/dist/langs/python-3.11.3.tar.gz?url'
import clang from '../node_modules/@runno/sandbox/dist/langs/clang.wasm?url'
import ld from '../node_modules/@runno/sandbox/dist/langs/wasm-ld.wasm?url'
import headers from '../node_modules/@runno/sandbox/dist/langs/clang-fs.tar.gz?url'

type Sample={input:string,expected:string}
type Result={actual:string,status:string}
type Reply={failed?:boolean,ready?:boolean,error?:string,bytes?:Uint8Array,actual?:string,status?:string}
let files:Promise<ArrayBuffer[]>|undefined
let compiler:Worker|undefined
let ready:Promise<Worker>|undefined
let running=false
const normalized=(s:string)=>s.replace(/\r\n?/g,'\n').replace(/\n$/,'')
const timeout='运行超时'

function request(worker:Worker,data:unknown,ms:number,signal?:AbortSignal):Promise<Reply>{
 return new Promise((resolve,reject)=>{
  const end=()=>{
   clearTimeout(timer)
   signal?.removeEventListener('abort',abort)
   worker.onmessage=worker.onerror=worker.onmessageerror=null
  }
  const abort=()=>{end();reject(Error('已停止自测'))}
  const timer=setTimeout(()=>{end();reject(Error(timeout))},ms)
  signal?.addEventListener('abort',abort,{once:true})
  worker.onerror=worker.onmessageerror=()=>{end();reject(Error('浏览器工作线程异常，请重试。'))}
  worker.onmessage=({data})=>{end();resolve(data)}
  if(signal?.aborted)return abort()
  try{worker.postMessage(data)}catch(e){end();reject(e)}
 })
}

function reset(){
 compiler?.terminate()
 compiler=undefined
 ready=undefined
}

async function initialize(){
 if(typeof WebAssembly==='undefined')throw Error('请使用支持 WebAssembly 的新版 Chrome 或 Edge。')
 files??=Promise.all([wasm,sdk,lib].map(async url=>{
  const r=await fetch(url,{signal:AbortSignal.timeout(60000),cache:'force-cache'})
  if(!r.ok)throw Error()
  return r.arrayBuffer()
 })).catch(()=>{files=undefined;throw Error('Java 资源加载失败，请检查与考试机的连接后重试。')})
 const assets=await files
 compiler=new Compiler()
 const init=await request(compiler,{assets},30000)
 if(!init.ready)throw Error('无法初始化 Java 编译器，请使用支持 WasmGC 的新版 Chrome 或 Edge。')
 return compiler
}
function prepareJava(){
 return ready??=initialize().catch(e=>{reset();throw e})
}


type Tools={module:WebAssembly.Module,library:ArrayBuffer,linker?:WebAssembly.Module}
const tools=new Map<string,Promise<Tools>>()
async function getTools(python:boolean):Promise<Tools>{
 async function get(url:string){
  const res=await fetch(url,{cache:'force-cache',signal:AbortSignal.timeout(120000)})
  if(!res.ok)throw Error()
  return res
 }
 const compile=(url:string)=>WebAssembly.compileStreaming(get(url))
 const [module,library,linker]=await Promise.all([
  compile(python?py:clang),
  get(python?pyLib:headers).then(r=>new Response(r.body!.pipeThrough(new DecompressionStream('gzip'))).arrayBuffer()),
  python?undefined:compile(ld)
 ])
 return {module,library,linker}
}
export async function prepareLocal(language:string){
 if(language==='Java'){await prepareJava();return}
 if(!['C','C++','Python'].includes(language))throw Error('该语言不支持自测')
 const key=language==='Python'?'Python':'C/C++'
 if(!tools.has(key))tools.set(key,getTools(key==='Python').catch(()=>{
  tools.delete(key)
  throw Error(key+' 资源加载失败，请检查与考试平台的连接及浏览器版本后重试。')
 }))
 return tools.get(key)!
}

async function build(language:string,source:string,env:Tools|undefined,signal:AbortSignal){
 const java=language==='Java'
 const worker=java?await prepareJava():new WasiWorker()
 try{
  const compiled=await request(worker,{language,source,...env},30000,signal)
  if(!compiled.bytes&&!compiled.error&&java)reset()
  return compiled
 }catch(e){
  if(java)reset()
  throw e instanceof Error&&e.message===timeout?Error('本地编译超时，请精简代码后重试。'):e
 }finally{if(!java)worker.terminate()}
}

export async function runLocal(language:string,source:string,samples:Sample[],signal:AbortSignal,progress:(s:string)=>void){
 if(running)throw Error('当前页面已有自测在运行。')
 if(new TextEncoder().encode(source).length>262144)throw Error('源码超过 256 KiB。')
 running=true
 try{
  progress('准备本地环境…')
  const env=await prepareLocal(language)
  signal.throwIfAborted()
  const java=language==='Java'
  let program:object
  if(language==='Python')program={...env,source}
  else{
   progress('正在本机编译…')
   const compiled=await build(language,source,env,signal)
   if(compiled.error)return {error:'编译失败\n'+compiled.error,rows:[]}
   if(!compiled.bytes)throw Error('本地编译失败，请检查程序入口和类库兼容性。')
   program=java?{bytes:compiled.bytes}:{module:await WebAssembly.compile(new Uint8Array(compiled.bytes))}
  }
  const rows:Result[]=[]
  for(const sample of samples){
   signal.throwIfAborted()
   progress('本机运行 '+(rows.length+1)+' / '+samples.length)
   const instance=java?new Execution():new WasiWorker()
   try{
    const r=await request(instance,{...program,language,input:sample.input},3000,signal)
    const actual=r.actual??''
    const status=r.status||(normalized(actual)===normalized(sample.expected)?'通过':'输出错误')
    rows.push({actual:actual.length>16384?actual.slice(0,16384)+'…（已截断）':actual,status})
   }catch(e){
    if(!(e instanceof Error)||e.message!==timeout)throw e
    rows.push({status:timeout,actual:''})
   }finally{instance.terminate()}
  }
  return {rows,error:''}
 }finally{running=false}
}

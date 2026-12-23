import {WASI,type WASIFS} from '@runno/wasi'

const stamp=new Date(0)
const timestamps={access:stamp,change:stamp,modification:stamp}
const decode=new TextDecoder()

// Only regular files from the two bundled, version-pinned SDK archives.
function unpack(buffer:ArrayBuffer):WASIFS{
 const fs:WASIFS={}
 for(let at=0;at+512<=buffer.byteLength;){
  const header=new Uint8Array(buffer,at,512)
  if(!header[0])break
  const name=decode.decode(header.subarray(0,100)).split('\0')[0]
  const size=parseInt(decode.decode(header.subarray(124,136)),8)
  if(!Number.isSafeInteger(size)||size<0)throw Error('无效的标准库')
  at+=512
  if(header[156]===48||header[156]===0){
   const path='/'+name
   fs[path]={path,timestamps,mode:'binary',content:new Uint8Array(buffer,at,size)}
  }
  at+=Math.ceil(size/512)*512
 }
 return fs
}

type Job={language:string,source:string,input?:string,library?:ArrayBuffer,module:WebAssembly.Module,linker?:WebAssembly.Module}
self.onmessage=async({data}:MessageEvent<Job>)=>{
 const {language,source,input,module,library,linker}=data
 let output='',errors='',count=0
 const limit=65536
 const stdin=new TextEncoder().encode(input??'')
 let offset=0
 const write=(s:string,err:boolean)=>{
  count+=s.length
  if(count>limit)throw Error('输出超限')
  if(err)errors+=s
  else output+=s
 }
 async function start(mod:WebAssembly.Module,args:string[],fs:WASIFS){
  const wasi=new WASI({args,fs,env:{}})
  // WASI reads byte ranges, which may split a UTF-8 character.
  const read=wasi.fd_read.bind(wasi)
  wasi.fd_read=(fd,ptr,n,ret)=>{
   if(fd!==0)return read(fd,ptr,n,ret)
   const view=new DataView(wasi.memory.buffer)
   const initial=offset
   for(let i=0;i<n&&offset<stdin.length;i++,ptr+=8){
    const dest=view.getUint32(ptr,true)
    const part=stdin.subarray(offset,offset+view.getUint32(ptr+4,true))
    new Uint8Array(view.buffer,dest,part.length).set(part)
    offset+=part.length
   }
   view.setUint32(ret,offset-initial,true)
   return 0
  }
  const out=new TextDecoder(),err=new TextDecoder()
  const fileWrite=wasi.fd_write.bind(wasi)
  wasi.fd_write=(fd,ptr,n,ret)=>{
   if(fd!==1&&fd!==2)return fileWrite(fd,ptr,n,ret)
   const view=new DataView(wasi.memory.buffer)
   let written=0
   for(let i=0;i<n;i++,ptr+=8){
    const bytes=new Uint8Array(view.buffer,view.getUint32(ptr,true),view.getUint32(ptr+4,true))
    for(let pos=0;pos<bytes.length;pos+=4096)
     write((fd===1?out:err).decode(bytes.subarray(pos,pos+4096),{stream:true}),fd===2)
    written+=bytes.length
   }
   view.setUint32(ret,written,true)
   return 0
  }
  const instance=await WebAssembly.instantiate(mod,wasi.getImportObject())
  const result=wasi.start({instance,module:mod})
  write(out.decode(),false)
  write(err.decode(),true)
  return result
 }
 try{
  const fs=library?unpack(library):{}
  const python=language==='Python'
  const cpp=language==='C++'
  const path=python?'/main.py':cpp?'/main.cpp':'/main.c'
  if(library)fs[path]={path,timestamps,mode:'string',content:source}
  if(linker){
   const build=await start(module,['clang','-cc1','-triple','wasm32-unknown-wasi','-emit-obj','-isysroot','/sys',
    ...(cpp?['-internal-isystem','/sys/include/c++/v1']:[]),
    '-internal-isystem','/sys/include','-internal-isystem','/sys/lib/clang/8.0.1/include',
    '-ferror-limit','4','-O0','-o','/main.o','-x',cpp?'c++':'c',cpp?'-std=c++17':'-std=c17',path],fs)
   if(build.exitCode!==0)throw Error('编译失败')
   const result=await start(linker,['wasm-ld','--no-threads','-z','stack-size=1048576','-L/sys/lib/wasm32-wasi',
    '/sys/lib/wasm32-wasi/crt1.o','/main.o',...(cpp?['-lc++','-lc++abi']:[]),'-lc',
    '/sys/lib/clang/8.0.1/lib/wasi/libclang_rt.builtins-wasm32.a','-o','/main.wasm'],build.fs)
   const file=result.fs['/main.wasm']
   if(result.exitCode!==0||file?.mode!=='binary')throw Error('链接失败')
   self.postMessage({bytes:file.content})
   return
  }
  const result=await start(module,python?['python','-B',path]:['main'],fs)
  self.postMessage({actual:output,status:result.exitCode===0?'':('运行异常 '+errors.slice(-700))})
 }catch(e){
  const detail=errors.slice(-1400)||(e as Error).message
  if(linker)self.postMessage({error:detail})
  else self.postMessage({actual:output,status:count>limit?'输出超限':'运行异常 '+detail.slice(-700)})
 }
}

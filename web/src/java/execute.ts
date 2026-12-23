import {load} from '@live-codes/java-wasm/dist/teavm/compiler.wasm-runtime.js'

// A fresh worker and Wasm instance for every input. No filesystem or dynamic module imports.
self.onmessage=async ({data})=>{
 const stdin=new TextEncoder().encode(data.input)
 let index=0, actual='',size=0
 const limit=65536
 function write(code:number,stdout:boolean){
  if(++size>limit)throw Error('limit')
  if(stdout)actual+=String.fromCharCode(code)
 }
 try{
  const program=await load(data.bytes,{
   noAutoImports:true,
   installImports(imports){
    Object.assign(imports.teavmConsole??={},{
     readStdin:()=>index<stdin.length?stdin[index++]:-1,
     putcharStdout:(code:number)=>write(code,true),
     putcharStderr:(code:number)=>write(code,false)
    })
   }
  })
  await new Promise<void>(done=>program.exports.main([],done))
  self.postMessage({actual,status:size>limit?'输出超限':''})
 }catch{
  self.postMessage({actual,status:size>limit?'输出超限':'运行异常'})
 }
}

import {load} from '@live-codes/java-wasm/dist/teavm/compiler.wasm-runtime.js'

let compiler:ReturnType<Awaited<ReturnType<typeof load>>['exports']['createCompiler']>
const errors:string[]=[]
self.onmessage=async ({data})=>{
 try{
  if(data.assets){
   const [wasm,sdk,lib]=data.assets as ArrayBuffer[]
   compiler=(await load(new Uint8Array(wasm),{noAutoImports:true})).exports.createCompiler()
   compiler.setSdk(new Int8Array(sdk))
   compiler.setTeaVMClasslib(new Int8Array(lib))
   compiler.onDiagnostic(d=>{
    if(d.severity==='error'&&errors.length<5)errors.push((d.lineNumber>0?'第 '+d.lineNumber+' 行　':'')+String(d.message).slice(0,400))
   })
   self.postMessage({ready:true})
   return
  }
  errors.length=0
  compiler.clearSourceFiles()
  compiler.clearOutputFiles()
  compiler.addSourceFile('Main.java',data.source)
  if(!compiler.compile()||!compiler.generateWebAssembly({mainClass:'Main',outputName:'app',optimizationLevel:'SIMPLE'})){
   self.postMessage({error:errors.join('\n')||'请检查 Main 类、main 方法和使用的 Java API。'})
   return
  }
  const bytes=compiler.getWebAssemblyOutputFile('app.wasm')
  if(!bytes?.length)throw Error()
  self.postMessage({bytes:new Uint8Array(bytes)})
 }catch{
  self.postMessage({failed:true})
 }
}

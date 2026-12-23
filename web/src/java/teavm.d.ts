declare module '@live-codes/java-wasm/dist/teavm/compiler.wasm-runtime.js' {
  interface Compiler {
    setSdk(bytes:Int8Array):void
    setTeaVMClasslib(bytes:Int8Array):void
    onDiagnostic(callback:(d:{lineNumber:number,severity:string,message:string})=>void):void
    clearSourceFiles():void
    clearOutputFiles():void
    addSourceFile(name:string,source:string):void
    compile():boolean
    generateWebAssembly(options:{outputName:string,mainClass:string,optimizationLevel:string}):boolean
    getWebAssemblyOutputFile(name:string):Int8Array
  }
  export function load(bytes:Uint8Array,options:{
    noAutoImports:boolean
    installImports?:(imports:Record<string,unknown>)=>void
  }):Promise<{exports:{createCompiler():Compiler,main(args:string[],done:()=>void):void}}>
}

// Build a self-contained worker for the Windows AppContainer. No npm or
// project module resolution is needed on the grading computer.
const path=require('node:path')
const esbuild=require('../../web/node_modules/esbuild')
esbuild.build({
 entryPoints:[path.join(__dirname,'worker.cjs')],
 outfile:process.argv[2],bundle:true,platform:'node',target:'node24',minify:true,
 external:['./tools/edr.node','./helper-solc.cjs'],
 plugins:[{name:'pinned-edr',setup(build){
  build.onResolve({filter:/\/common\/napi-rs$/},()=>({path:'edr',namespace:'native'}))
  build.onLoad({filter:/.*/,namespace:'native'},()=>({
   resolveDir:__dirname,contents:"exports.requireNapiRsModule=id=>{if(id!=='@nomicfoundation/edr')throw Error('unknown native module');return require('./tools/edr.node')}"
  }))
 }}]
}).catch(()=>process.exitCode=1)

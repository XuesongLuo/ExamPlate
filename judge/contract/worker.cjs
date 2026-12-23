// Executed only in a disposable AppContainer + Job. vm supplies the test API,
// it is NOT a security boundary. No archive filenames are used as disk paths.
'use strict'
const fs=require('node:fs'), vm=require('node:vm'), assert=require('node:assert/strict')
const {stripTypeScriptTypes}=require('node:module')
const {EdrProviderWrapper}=require('hardhat/internal/hardhat-network/provider/provider')
const ethers=require('ethers'), chai=require('../../web/node_modules/chai')
const fail=message=>{throw new Error(message)}
async function run({test,output}){
 const provider=await EdrProviderWrapper.create({
  hardfork:'cancun',chainId:31337,networkId:31337,blockGasLimit:12000000,minGasPrice:0n,
  chains:new Map(),automine:true,intervalMining:0,mempoolOrder:'fifo',
  throwOnCallFailures:true,throwOnTransactionFailures:true,allowUnlimitedContractSize:false,
  enableRip7212:false,initialDate:new Date('2025-01-01T00:00:00Z'),
  genesisAccounts:[1,2,3,4].map(i=>({privateKey:'0x'+String(i).padStart(64,'0'),balance:'10000000000000000000000'}))
 },{enabled:false})
 const rpc=(method,params=[])=>provider.request({method,params})
 const browser=new ethers.BrowserProvider(provider,undefined,{cacheTimeout:-1})
 const readArtifact=async name=>{
  const matches=[]
  for(const [sourceName,entries] of Object.entries(output.contracts)){
   for(const [contractName,c] of Object.entries(entries)){
    if(name===contractName||name===sourceName+':'+contractName)
     matches.push({contractName,sourceName,abi:c.abi,bytecode:'0x'+c.evm.bytecode.object})
   }
  }
  if(matches.length!==1)fail('artifact')
  return matches[0]
 }
 const getSigners=()=>Promise.all([0,1,2,3].map(i=>browser.getSigner(i)))
 const getContractFactory=async(name,signer)=>{
  const a=await readArtifact(name)
  return new ethers.ContractFactory(a.abi,a.bytecode,signer??await browser.getSigner())
 }
 const api={network:{name:'hardhat',provider},artifacts:{readArtifact,getBuildInfo:async()=>({output})},
  ethers:{...ethers,provider:browser,getSigners,getContractFactory,
   deployContract:async(name,args=[])=>(await getContractFactory(name)).deploy(...args)}}
 const modules=new Map([['hardhat',api],['ethers',ethers],['chai',chai],['assert',assert],
  ['node:assert',assert],['node:assert/strict',assert],['assert/strict',assert]])
 const load=id=>{
  if(id==='solc')return {compile:input=>require('./helper-solc.cjs').cwrap('solidity_compile','string',['string','number','number'])(input,0,0)}
  if(!modules.has(id))fail('module')
  return modules.get(id)
 }
 const registered=new Map(),before=[],each=[],afterEach=[],after=[]
 let frozen=false
 function register(id,fn){
  if(frozen||!test.rules.includes(id)||registered.has(id)||typeof fn!=='function')fail('rule')
  registered.set(id,fn)
 }
 function describe(name,fn){
  if(frozen||typeof fn!=='function'||fn.call({})!==undefined)fail('suite')
 }
 const globals={require:load,describe,it:register,score:register,ethers:api.ethers,expect:chai.expect,
  before:f=>before.push(f),beforeEach:f=>each.push(f),afterEach:f=>afterEach.push(f),after:f=>after.push(f)}
 const context=vm.createContext(globals,{codeGeneration:{strings:false,wasm:false}})
 const source=/\.[cm]?ts$/.test(test.filename)?stripTypeScriptTypes(test.source):test.source
 const mod=new vm.SourceTextModule(source,{context})
 await mod.link(async id=>{
  const obj=load(id),keys=Object.keys(obj).filter(k=>k!=='default')
  return new vm.SyntheticModule([...keys,'default'],function(){
   for(const k of keys)this.setExport(k,obj[k])
   this.setExport('default',obj)
  },{context})
 })
 await mod.evaluate()
 frozen=true
 if(registered.size!==test.rules.length)fail('missing rule')
 const invoke=async (fn,ctx)=>{
  if(typeof fn!=='function'||fn.length)fail('async functions only')
  await fn.call(ctx)
 }
 const suite={}
 for(const f of before)await invoke(f,suite)
 const results=[]
 for(const id of test.rules){
  const snapshot=await rpc('evm_snapshot'),ctx=Object.create(suite)
  let status='pass'
  try{
   for(const f of each)await invoke(f,ctx)
   await invoke(registered.get(id),ctx)
  }catch(e){
   if(e instanceof assert.AssertionError||e instanceof chai.AssertionError)status='assert'
   else if(e?.code==='CALL_EXCEPTION'&&typeof e.data==='string')status='revert'
   else throw e
  }
  for(const f of afterEach)await invoke(f,ctx)
  if(await rpc('evm_revert',[snapshot])!==true)fail('snapshot')
  results.push({id,status})
 }
 for(const f of after)await invoke(f,suite)
 return results
}
run(JSON.parse(fs.readFileSync(0,'utf8'))).then(results=>{
 fs.writeFileSync(1,JSON.stringify(results))
 process.exit(0)
},error=>{
 console.error(String(error).slice(0,300))
 process.exit(1)
})

import {sources,rows} from './practice.mjs'
import {makeRubrics,verifySamples} from './rubrics.mjs'
import {createRequire} from 'node:module'
import {execFileSync} from 'node:child_process'
import assert from 'node:assert/strict'
import {resolve} from 'node:path'
const solc=resolve('.tools/solc.exe')
process.chdir('judge/contract')
const require=createRequire(resolve('package.json'))
const {ethers}=require('ethers')
const provider=new ethers.BrowserProvider(require('hardhat').network.provider)
const signer=await provider.getSigner(),other=await provider.getSigner(1)
assert.match(execFileSync(solc,['--version'],{encoding:'utf8'}),/Version: 0\.8\.30\+/)
const compiled=new Map()
async function deploy(i,...args){
 const code=typeof i==='string'?i:sources[i-1].code
 if(!compiled.has(code)){
  const output=execFileSync(solc,['--combined-json','abi,bin,ast','-'],{input:code,timeout:15000,stdio:'pipe'})
  const {contracts,sources:units}=JSON.parse(output)
  const ast=units['<stdin>'].AST.nodes.find(v=>v.nodeType==='ContractDefinition'&&v.name==='T')
  compiled.set(code,{...contracts['<stdin>:T'],ast})
 }
 const {abi,bin}=compiled.get(code)
 return await (await new ethers.ContractFactory(abi,bin,signer).deploy(...args)).waitForDeployment()
}
const eq=assert.equal,fail=p=>assert.rejects(p,e=>e.code==='CALL_EXCEPTION')

const call=async(c,f,...args)=>{await (await c[f](...args)).wait()}
const tests={
5:async c=>{eq(await c.count([3,4,5],4),1n);eq(await c.count([],0),0n)},
6:async c=>{for(const n of [2n,8n]){eq(await c.take.staticCall(),n);await call(c,'take')}await fail(c.take.staticCall())},
7:async c=>{eq(await c.min([7,2,9]),2n);eq(await c.min([0]),0n);await fail(c.min([]))},
8:async c=>{await call(c,'change',2,8);eq(await c.a(2),8n);await fail(c.change.staticCall(3,0))},
15:async c=>{for(const n of [3,2])await call(c,'add',n);eq(await c.points(signer.address),5n)},
16:async c=>{await call(c,'put',3,80);eq(await c.get(signer.address,3),80n);eq(await c.get(signer.address,4),0n)},
17:async c=>{await call(c,'sign');eq(await c.total(),1n);await fail(c.sign.staticCall())},
18:async c=>{for(const n of [2,4])await call(c,'add',7,n);eq(await c.stock(7),6n);await fail(c.add.staticCall(1,0))},
25:async c=>eq(await c.value(),9n),
26:async c=>eq(await c.get(),14n),
27:async c=>eq(await c.get(),7n),
28:async c=>{eq(await c.price(2),11n);eq(await c.price(0),3n)},
35:async c=>eq(await c.len(),8n),
36:async c=>eq(await c.next(left.target),3n),
37:async c=>{eq(await c.valid(9),true);eq(await c.valid(10),false)},
38:async c=>eq(await c.sum(left.target,right.target),7n),
}
const helper='// SPDX-License-Identifier: MIT\npragma solidity ^0.8.20; contract T { uint public value; constructor(uint n){value=n;} function accept(uint x) external view returns(bool){return x%value==0;} }'
const left=await deploy(helper,2),right=await deploy(helper,5)
for(const [i,s] of sources.entries()){
 if(s.mode==='独立编程')continue
 const n=i+1,c=await deploy(n,...(n===26?[7]:[]))
 if(s.mode==='阅读'){
  const row=rows[n]
  eq(await c.run.staticCall(),BigInt(row[4+'ABCD'.indexOf(row[8])]))
 }
 else await tests[n](c,s.code)
 if(s.mode==='程序改错'){
  if(n===27 || n===37){
   await assert.rejects(deploy(s.template),e=>e.stderr?.toString().includes('Error:'))
  }else{
   const buggy=await deploy(s.template)
   await assert.rejects(tests[n](buggy),e=>['ERR_ASSERTION','CALL_EXCEPTION'].includes(e.code))
  }
 }
 console.log(n,'ok')
}


const grade=await makeRubrics({deploy,signer,other,left,right,max:ethers.MaxUint256,ast:code=>compiled.get(code).ast})
await verifySamples(sources,grade)

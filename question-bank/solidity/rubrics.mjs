// Only called with repository fixtures. Fresh deployment per criterion. Infrastructure
// errors stop generation, never translate them into a failed test or a zero score.
import assert from 'node:assert/strict'
import {algorithms} from './algorithms.mjs'
import {mistakes} from './mistakes.mjs'
import variants from './variants.json' with {type:'json'}

const eq=assert.equal
const send=async tx=>(await tx).wait()
const reverted=e=>e.code==='CALL_EXCEPTION' && typeof e.data==='string' && /^0x([a-f0-9]{2})*$/i.test(e.data)
const rejects=p=>assert.rejects(p,reverted)
const array=async (p,a)=>assert.deepEqual(Array.from(await p),a.map(BigInt))
const replace=(source,[from,to])=>{
 assert.ok(source.includes(from),'stale fixture: '+from)
 return source.replace(from,to)
}

// Identical ABI output does not imply the requested public storage or inheritance.
function declarations(n,ast){
 const base={29:'Counter',30:'Scale',39:'IStore'}[n]
 if(base)assert.ok(ast.baseContracts.some(b=>b.baseName.name===base))
 const field={
  10:['a','uint256[]'],19:['freq','mapping(uint256 => uint256)'],
  20:['done','mapping(address => mapping(uint256 => bool))']
 }[n]
 if(field){
  const v=ast.nodes.find(v=>v.stateVariable && v.name===field[0])
  eq(v?.visibility,'public')
  eq(v.typeDescriptions.typeString,field[1])
 }
 const methods={9:['reverse'],10:['add','remove'],19:['record'],20:['finish','count'],
  29:['step'],30:['batch'],39:['put','get'],40:['count']}
 for(const name of methods[n]){
  const f=ast.nodes.find(v=>v.nodeType==='FunctionDefinition' && v.name===name)
  eq(f?.visibility,n===29?'public':'external')
  if(n===29)assert.ok(f.overrides)
  for(const p of f.parameters.parameters)if(p.typeName.nodeType==='ArrayTypeName')eq(p.storageLocation,'calldata')
 }
}

export async function makeRubrics({deploy,signer,other,left,right,max,ast}){
 const sentinel=await deploy(`pragma solidity ^0.8.20;
 contract T { function accept(uint x) external pure returns(bool){require(x != 17); return true;} }`)
 const add=async(c,...a)=>{for(const x of a)await send(c.add(x))}
 const me=signer.address,them=other.address
 function signature(c,name,mutability,output){
  const f=c.interface.getFunction(name)
  assert.ok(f)
  eq(f.stateMutability,mutability)
  eq(f.outputs.map(x=>x.type).join(','),output)
 }
 const checks={
  9:[
   c=>signature(c,'reverse(uint256[])','pure','uint256[]'),
   async c=>{for(const a of [[1,9,3],[max,3,2,1],[1,4,2,7,6]])await array(c.reverse(a),a.toReversed())},
   async c=>{
    const a=[0n,max,4n,4n,0n,4n]
    assert.deepEqual(Array.from(await c.reverse(a)).sort(),a.sort())
   },
   async c=>{await array(c.reverse([]),[]);await array(c.reverse([7]),[7])}
  ],
  10:[
   async c=>{await add(c,4,6);eq(await c.a(0),4n);eq(await c.a(1),6n)},
   async c=>{
    await add(c,4,6,9,11)
    await send(c.remove(1))
    eq(await c.a(1),11n);eq(await c.a(0),4n);eq(await c.a(2),9n)
   },
   async c=>{
    await add(c,4,6,9)
    for(const [i,length] of [[0,2],[1,1],[0,0]]){
     await send(c.remove(i))
     await rejects(c.a(length))
     if(length)await c.a(length-1)
    }
   },
   async c=>{await rejects(c.remove.staticCall(0));await add(c,5);await rejects(c.remove.staticCall(1))}
  ],
  19:[
   c=>{signature(c,'freq(uint256)','view','uint256');signature(c,'record(uint256[])','nonpayable','')},
   async c=>{await send(c.record([max,4,8]));for(const x of [4,8,max])eq(await c.freq(x),1n);eq(await c.freq(1),0n)},
   async c=>{await send(c.record([7,7,3]));await send(c.record([7]));eq(await c.freq(7),3n);eq(await c.freq(3),1n)},
   async c=>{await send(c.record([0,4]));await send(c.record([]));eq(await c.freq(0),1n);eq(await c.freq(4),1n)}
  ],
  20:[
   c=>signature(c,'done(address,uint256)','view','bool'),
   async c=>{
    await send(c.finish(7));eq(await c.done(me,7),true);eq(await c.done(them,7),false)
    await send(c.connect(other).finish(7));await send(c.finish(9))
    eq(await c.done(them,7),true);eq(await c.done(them,9),false);eq(await c.done(me,9),true)
   },
   async c=>{
    await send(c.finish(1));await send(c.finish(2))
    eq(await c.connect(other).count(me),2n);eq(await c.count(them),0n)
    await send(c.connect(other).finish(1));eq(await c.count(them),1n)
   },
   async c=>{
    await send(c.finish(0));eq(await c.done(me,0),true)
    const before=await c.count(me)
    await rejects(c.finish.staticCall(0));eq(await c.count(me),before)
   }
  ],
  29:[
   c=>signature(c,'step()','nonpayable',''),
   async(c,code)=>{
    // Count actual calls, including indirect calls from private helpers.
    const probe=await deploy(replace(code,['uint public n;', 'uint public n; uint public calls;']).replace('++n;', '++calls; ++n;'))
    await send(probe.step());eq(await probe.calls(),1n)
    await send(probe.step());eq(await probe.calls(),2n)
   },
   async c=>{for(const n of [3n,6n,9n]){await send(c.step());eq(await c.n(),n)}},
   async c=>{
    await send(c.step());await send(c.reset());eq(await c.n(),0n)
    await send(c.reset());eq(await c.n(),0n);await send(c.step());eq(await c.n(),3n)
   }
  ],
  30:[
   async(c,code)=>{
    const probe=await deploy(replace(code,['uint internal factor;', 'uint public factor;']),17)
    eq(await probe.factor(),17n)
   },
   async(c,code)=>{
    const probe=await deploy(replace(code,['return n * factor;', 'return n * factor + 17;']),3)
    await array(probe.batch([2,0,4]),[23,17,29])
   },
   async c=>{await array(c.batch([2,0,4,2]),[6,0,12,6]);await array(c.batch([9]),[27])},
   async(c,code)=>{await array(c.batch([]),[]);await array((await deploy(code,0)).batch([0,max]),[0,0])}
  ],
  39:[
   c=>{signature(c,'get(uint256)','view','uint256');signature(c,'put(uint256,uint256)','nonpayable','')},
   async c=>{await send(c.put(2,9));await send(c.put(max,8));eq(await c.get(2),9n);eq(await c.get(max),8n)},
   async c=>{await send(c.put(2,9));await send(c.put(2,4));eq(await c.get(2),4n)},
   async c=>{eq(await c.get(3),0n);await send(c.put(2,4));await send(c.put(2,0));eq(await c.get(2),0n)}
  ],
  40:[
   c=>signature(c,'count(address,uint256[])','view','uint256'),
   async c=>{for(const a of [[17,2,3],[2,17,3],[2,3,17]])await rejects(c.count(sentinel.target,a))},
   async c=>{
    eq(await c.count(left.target,[2,3,4,5]),2n);eq(await c.count(right.target,[2,3,4,5]),1n)
    eq(await c.count(right.target,[10,15,11]),2n)
   },
   async c=>{
    eq(await c.count(left.target,[]),0n)
    for(const x of [2,3])eq(await c.count(left.target,[x,x,x]),3n*await c.count(left.target,[x]))
   }
  ]
 }
 return async(n,code)=>{
  const passed=[]
  for(const [index,check] of checks[n].entries()){
   const c=await deploy(code,...(n===30?[3]:[]))
   try{
    if(index===0)declarations(n,ast(code))
    await check(c,code)
    passed.push(true)
   }catch(e){
    if(!(e instanceof assert.AssertionError || reverted(e)))throw e
    passed.push(false)
   }
  }
  return passed
 }
}

export async function verifySamples(sources,grade){
 for(const [index,s] of sources.entries()){
  if(s.mode!=='独立编程')continue
  const n=index+1,id='SOL-X'+String(n).padStart(3,'0')
  let count=0
  async function verify(name,code,missed=[]){
   const passed=await grade(n,code)
   assert.deepEqual(passed,[1,2,3,4].map(i=>!missed.includes(i)),id+' '+name)
   count++
  }
  await verify('参考实现',s.code)
  for(const change of variants[id])await verify('等价写法',replace(s.code,change))
  const mutation=mistakes[id.slice(4)]
  await verify('单项反例',replace(s.code,mutation),[mutation[2]+1])
  const [body,defect,failed]=algorithms[n]
  const alternate=replace(s.template,['// TODO',body])
  await verify('替代算法',alternate)
  await verify('替代算法反例',replace(alternate,defect),failed)
  if(n===39)await verify('接口相同但未继承',alternate.replace(' is IStore','').replaceAll(' override',''),[1])
  console.log(id,count,'implementations × 4 criteria passed')
 }
}

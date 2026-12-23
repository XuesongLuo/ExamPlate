// Each exported cell is a complete Hardhat 2 / ethers 6 Mocha test file.
// Reference source and test file are separate. Points live only in the rubric.
import assert from 'node:assert/strict'
const targets={B037:'Registry',B038:'Groups',B039:'BonusScore',B040:'ParcelFee'}
const tests={
 B037:[
  "eq(field('ids'),'uint256[]'); eq(field('seen'),'mapping(uint256 => bool)'); fn('add(uint256)'); fn('size()')",
  "await send(c.add(8)); await send(c.add(0)); eq(await c.ids(0),8n); eq(await c.ids(1),0n)",
  "await send(c.add(7)); eq(await c.seen(7),true); eq(await c.seen(8),false)",
  "await send(c.add(8)); await send(c.add(0)); await rejects(c.add.staticCall(0)); eq(await c.size(),2n); eq(await c.ids(0),8n); eq(await c.ids(1),0n)",
  "eq(await c.size(),0n); await send(c.add(2)); eq(await c.size(),1n); await send(c.add(4)); eq(await c.size(),2n)"
 ],
 B038:[
  "eq(field('items'),'mapping(uint256 => uint256[])'); fn('append(uint256,uint256)'); fn('size(uint256)')",
  "for(const x of [7,0,7]) await send(c.append(4,x)); for(const [i,x] of [7n,0n,7n].entries()) eq(await c.items(4,i),x)",
  "await send(c.append(4,7)); await send(c.append(5,9)); eq(await c.items(4,0),7n); eq(await c.size(4),1n)",
  "for(const x of [1,2,3]) await send(c.append(4,x)); await rejects(c.append.staticCall(4,8)); for(let i=0;i<3;i++) eq(await c.items(4,i),BigInt(i+1)); await send(c.append(5,6)); eq(await c.items(5,0),6n)",
  "eq(await c.size(8),0n); await send(c.append(5,7)); eq(await c.size(5),1n); eq(await c.size(8),0n)"
 ],
 B039:[
  "inherits('BaseScore'); inherits('IScore'); fn('passed(uint256)')",
  "superCall('calc')",
  "eq(await c.calc(0),5n); eq(await c.calc(95),100n); eq(await c.calc(100),100n)",
  "const i = await asInterface('IScore'); eq(await i.passed(54),false); eq(await i.passed(55),true)",
  "await rejects(c.calc(101)); await rejects(c.passed(101))"
 ],
 B040:[
  "inherits('BaseFee'); inherits('IFee'); fn('affordable(uint256,uint256)')",
  "superCall('cost')",
  "eq(await c.cost(4),12n); eq(await c.cost(5),13n); eq(await c.cost(20),58n)",
  "const i = await asInterface('IFee'); eq(await i.affordable(5,12),false); eq(await i.affordable(5,13),true)",
  "for(const n of [0,21]){await rejects(c.cost(n)); await rejects(c.affordable(n,100))}"
 ],
 X005:["eq(await c.count([],2),0n); eq(await c.count([3],2),1n)","eq(await c.count([2,3,3,4,5],3),2n)"],
 X006:["eq(await c.take.staticCall(),2n)","await send(c.take()); await rejects(c.a(1)); eq(await c.take.staticCall(),8n); await send(c.take()); await rejects(c.take.staticCall())"],
 X007:["eq(await c.min([3]),3n); await rejects(c.min([]))","eq(await c.min([7,2,9]),2n); eq(await c.min([4,4,0]),0n)"],
 X008:["await send(c.change(2,8)); await rejects(c.change.staticCall(3,0))","await send(c.change(1,9)); eq(await c.a(1),9n); eq(await c.a(0),1n)"],
 X009:[
  "const f=fn('reverse(uint256[])'); eq(f.stateMutability,'pure'); eq(f.outputs[0].type,'uint256[]')",
  "array(await c.reverse([1,2,3,4]),[4,3,2,1]); array(await c.reverse([7,2,9]),[9,2,7])",
  "array(await c.reverse([0,7,7,0]),[0,7,7,0]); array(await c.reverse([0,0]),[0,0])",
  "array(await c.reverse([]),[]); array(await c.reverse([8]),[8])"
 ],
 X010:[
  "eq(field('a'),'uint256[]'); await send(c.add(6)); eq(await c.a(0),6n)",
  "for(const x of [4,6,9]) await send(c.add(x)); await send(c.remove(0)); eq(await c.a(0),9n); eq(await c.a(1),6n)",
  "await send(c.add(1)); await send(c.add(2)); await send(c.remove(1)); await rejects(c.a(1)); await send(c.remove(0)); await rejects(c.a(0))",
  "await rejects(c.remove.staticCall(0)); await send(c.add(1)); await rejects(c.remove.staticCall(1))"
 ],
 X015:["await send(c.add(4)); eq(await c.points(me),4n); eq(await c.points(other.address),0n)","await send(c.add(2)); await send(c.add(3)); eq(await c.points(me),5n)"],
 X016:["await send(c.put(3,80)); await send(c.put(4,90)); eq(await c.get(me,3),80n); eq(await c.get(me,4),90n)","await send(c.put(2,77)); eq(await c.connect(other).get(me,2),77n); eq(await c.get(other.address,2),0n)"],
 X017:["await send(c.sign()); await send(c.connect(other).sign()); eq(await c.total(),2n)","await send(c.sign()); eq(await c.seen(me),true); await rejects(c.sign.staticCall())"],
 X018:["await send(c.add(7,2)); eq(await c.stock(7),2n); eq(await c.stock(2),0n)","await send(c.add(7,2)); await send(c.add(7,5)); eq(await c.stock(7),7n); await rejects(c.add.staticCall(7,0))"],
 X019:[
  "eq(field('freq'),'mapping(uint256 => uint256)'); fn('record(uint256[])')",
  "await send(c.record([3,7])); eq(await c.freq(3),1n); eq(await c.freq(7),1n); eq(await c.freq(0),0n)",
  "await send(c.record([7,7])); await send(c.record([7])); eq(await c.freq(7),3n)",
  "await send(c.record([0,8])); await send(c.record([])); eq(await c.freq(0),1n); eq(await c.freq(8),1n)"
 ],
 X020:[
  "eq(field('done'),'mapping(address => mapping(uint256 => bool))'); fn('done(address,uint256)')",
  "await send(c.finish(1)); eq(await c.done(me,1),true); eq(await c.done(other.address,1),false); await send(c.connect(other).finish(1)); eq(await c.done(me,2),false)",
  "await send(c.finish(7)); eq(await c.connect(other).count(me),1n); eq(await c.count(other.address),0n)",
  "await send(c.finish(0)); eq(await c.done(me,0),true); const n=await c.count(me); await rejects(c.finish.staticCall(0)); eq(await c.count(me),n)"
 ],
 X025:["inherits('A')","ok(member('value').overrides); eq(await c.value(),9n)"],
 X026:["eq(await c.get(),14n); eq(await (await deploy(3)).get(),6n)","ok(nodes(member('get')).some(x=>x.name==='base')); eq(await c.get(),14n)"],
 X027:["eq(unit('A').nodes.find(x=>x.name==='x').visibility,'internal'); eq(await c.get(),7n)","ok(unit('A').nodes.find(x=>x.name==='get').virtual); ok(member('get').overrides)"],
 X028:["eq(await c.price(2)-await c.price(0),8n); eq(await c.price(7)-await c.price(0),28n)","eq(await c.price(0),3n); eq(await c.price(2),11n)"],
 X029:["inherits('Counter'); ok(member('step').overrides)","superCall('step')","await send(c.step()); eq(await c.n(),3n); await send(c.step()); eq(await c.n(),6n)","await send(c.step()); await send(c.reset()); await send(c.reset()); eq(await c.n(),0n); await send(c.step()); eq(await c.n(),3n)"],
 X030:["inherits('Scale'); array(await (await deploy(7)).batch([1]),[7])","ok(nodes(unit(name)).some(x=>x.nodeType==='FunctionCall' && x.expression.name==='mul'))","array(await c.batch([2,0,4]),[6,0,12]); array(await c.batch([3,3]),[9,9])","array(await c.batch([]),[]); array(await (await deploy(0)).batch([4,6]),[0,0])"],
 X035:["eq(unit('I').nodes.find(x=>x.name==='len').visibility,'external')","inherits('I'); eq(await c.len(),8n)"],
 X036:["eq(await c.next(await rule(2)),3n); eq(await c.next(await rule(9)),10n)","ok(nodes(member('next')).some(x=>x.memberName==='value')); eq(await c.next(await rule(4)),5n)"],
 X037:["eq(unit('I').nodes.find(x=>x.name==='valid').visibility,'external')","eq(fn('valid(uint256)').outputs[0].type,'bool'); eq(await c.valid(9),true); eq(await c.valid(10),false)"],
 X038:["const a=await rule(3); eq(await c.sum(a,await rule(2)),5n); eq(await c.sum(a,await rule(8)),11n)","eq(await c.sum(await rule(4),await rule(4)),8n)"],
 X039:["inherits('IStore'); fn('put(uint256,uint256)'); eq(fn('get(uint256)').stateMutability,'view')","await send(c.put(2,7)); await send(c.put(3,6)); eq(await c.get(2),7n); eq(await c.get(3),6n)","await send(c.put(2,9)); await send(c.put(2,4)); eq(await c.get(2),4n)","eq(await c.get(8),0n); await send(c.put(2,7)); await send(c.put(2,0)); eq(await c.get(2),0n)"],
 X040:["const f=fn('count(address,uint256[])'); eq(f.stateMutability,'view'); eq(f.outputs[0].type,'uint256')","ok(nodes(unit(name)).some(x=>x.memberName==='accept')); await rejects(c.count(await rule(0),[1]))","eq(await c.count(await rule(2),[2,3,4,5]),2n); eq(await c.count(await rule(5),[2,3,4,5]),1n)","const a=await rule(2); eq(await c.count(a,[]),0n); eq(await c.count(a,[4,4,3]),2n)"]
}

function suite(id,name,checks,ids){
 const body=checks.join(' ')
 const ast=/\b(member|field|unit|inherits|superCall)\(/.test(body)
 const args={X026:'7',X030:'3'}[id.slice(4)]??''
 const lines=[
  "const {network,artifacts}=require('hardhat'), {ethers}=require('ethers')",
  "const assert=require('node:assert/strict'), eq=assert.equal, ok=assert.ok",
  `describe('${id}',function(){`,
  `  const name='${name}', provider=new ethers.BrowserProvider(network.provider)`,
  "  let c, signer, other, me, artifact, ast",
  "  const deploy=async(...args)=>(await new ethers.ContractFactory(artifact.abi,artifact.bytecode,signer).deploy(...args)).waitForDeployment()",
  "  beforeEach(async()=>{",
  "    signer=await provider.getSigner(0); other=await provider.getSigner(1); me=signer.address",
  "    artifact=await artifacts.readArtifact(name)",
  ast&&"    ast=(await artifacts.getBuildInfo(artifact.sourceName+':'+name)).output.sources[artifact.sourceName].ast",
  `    c=await deploy(${args})`,
  "  })",
  body.includes('send(')&&"  const send=async tx=>(await tx).wait()",
  body.includes('rejects(')&&"  const rejects=p=>assert.rejects(p,e=>e.code==='CALL_EXCEPTION' && typeof e.data==='string')",
  body.includes('array(')&&"  const array=(a,b)=>assert.deepEqual(Array.from(a),b.map(BigInt))",
  body.includes('fn(')&&"  const fn=s=>{const f=c.interface.getFunction(s); ok(f,s); return f}",
  ast&&"  const unit=n=>ast.nodes.find(x=>x.nodeType==='ContractDefinition' && x.name===n)",
  ast&&"  const member=n=>unit(name).nodes.find(x=>x.name===n)",
  body.includes('field(')&&"  const field=n=>{eq(member(n).visibility,'public'); return member(n).typeDescriptions.typeString}",
  body.includes('inherits(')&&"  const inherits=n=>ok(unit(name).baseContracts.some(b=>b.baseName.name===n))",
  /nodes\(|superCall\(/.test(body)&&"  const nodes=x=>x && typeof x==='object' ? [x,...Object.values(x).flatMap(nodes)] : []",
  body.includes('superCall(')&&"  const superCall=n=>{ok(member(n).overrides); eq(nodes(unit(name)).filter(x=>x.memberName===n && x.expression?.name==='super').length,1)}",
  body.includes('asInterface(')&&"  const asInterface=async n=>new ethers.Contract(c.target,(await artifacts.readArtifact(n)).abi,signer)",
  body.includes('rule(')&&"  async function rule(n){",
  body.includes('rule(')&&"    const content='pragma solidity ^0.8.20; contract Rule{uint public value; constructor(uint v){value=v;} function accept(uint x) external view returns(bool){return x%value==0;}}'",
  body.includes('rule(')&&"    const settings={outputSelection:{'*':{'*':['abi','evm.bytecode.object']}}}",
  body.includes('rule(')&&"    const a=JSON.parse(require('solc').compile(JSON.stringify({language:'Solidity',sources:{rule:{content}},settings}))).contracts.rule.Rule",
  body.includes('rule(')&&"    return (await (await new ethers.ContractFactory(a.abi,a.evm.bytecode.object,signer).deploy(n)).waitForDeployment()).target",
  body.includes('rule(')&&"  }",
  ...checks.map((check,i)=>`  it('${ids[i]}',async()=>{ ${check} })`),
  "})"
 ]
 return lines.filter(Boolean).join('\n')
}

export function testRows(rows,rub){
 const data=[['题号','目标合约','编译器版本','测试文件名','评分项编号','测试代码']]
 for(const [id,,kind,...rest] of rows.slice(1)){
  if(kind!=='编程')continue
  const key=id.slice(4), name=targets[key]??'T'
  const ids=rub.filter(r=>r[0]===id).map(r=>r[1])
  assert.ok(tests[key]?.length && ids.length===tests[key].length,id+' 缺少测试')
  assert.deepEqual(ids,tests[key].map((_,i)=>'R'+(i+1)))
  const source=suite(id,name,tests[key],ids)
  assert.ok(source.length<=32767)
  data.push([id,name,rest[10],id+'.test.cjs',ids.join(','),source])
 }
 return data
}

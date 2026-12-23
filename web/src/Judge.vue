<script setup lang="ts">
import {ref,computed,onMounted,onUnmounted} from 'vue'
import {api} from './api'
const props=defineProps<{csrf:string,portable?:boolean,prefix?:string}>()
type Question={exam:number,item:string,title:string,prompt:string,language:string,rubric:{name:string,points:number}[],compiler?:string,test_cases?:Omit<Case,'public'>[],contract_test?:{filename:string,target:string,rules:string[],source:string}}
type Version=[number,number,string,boolean,boolean]
type Phase={ms:number,exit:number|null,memory:number|null,processes:number,status:string,isolated:boolean}
type Job={name:string,student:string,grade:string,eligible:number,ai:{rule:number,cents:number,reason:string}[]|null,id:number,attempt:number|null,group:string,round:number,state:string,details:{status:string,detail:string,awarded:number,skipped?:boolean,local?:boolean,run?:Phase,build?:Phase,link?:Phase}[],scores:(number|null)[]|null,updated:number,digest:string}
type Case={rule:number,input:string,expected:string,points:number,public:boolean}
type Config={environment?:string,image?:string,memory:number,seconds:number,cases:Case[]}
type Detail={config:Config,jobs:Job[],affected:[number,string,boolean][]}
const base=(props.prefix??'')+(props.portable?'/admin/api/judge':'/admin/api/cases')
const windows=ref(false)
function phase(p:Phase){
 return p.status+' · '+p.ms+' ms · 峰值 '+(p.memory==null?'不可用':(p.memory/1048576).toFixed(1)+' MiB')+' · '+p.processes+' 个进程'
}
function identity(j:Job){
 return j.attempt?[j.group,j.student,j.name,'#'+j.attempt].join(' · '):'参考验证'
}
function points(scores:(number|null)[]|null){
 return scores?.map(n=>n==null?'人工':n/100).join(' / ')??'—'
}
const items=ref<Question[]>([]),versions=ref<Version[]>([]),index=ref(0),id=ref(0),info=ref<Detail>()
const group=ref(''),exceptions=ref(false),message=ref(''),error=ref(''),busy=ref(false),editing=ref(false)
const q=computed(()=>items.value[index.value])
function automated(x?:Question){return !!(x?.contract_test||x?.test_cases?.length)}
const sol=computed(()=>q.value?.language==='Solidity')
const available=computed(()=>versions.value.filter(v=>v[1]===q.value?.exam&&v[2]===q.value?.item))
const version=computed(()=>available.value.find(v=>v[0]===id.value))
const latest=computed(()=>id.value===available.value[0]?.[0])
const jobs=computed(()=>info.value?.jobs.filter(j=>(!group.value||!j.attempt||group.value===j.group)&&(!exceptions.value||['待重试','验证失败','已派发'].includes(j.state)||j.details.some(d=>d.status!=='通过'))))
const draft=ref<Config>({image:'',memory:512,seconds:10,cases:[]})
const aiReady=ref(false),afterImport=ref(false),progress=ref(''),stop=ref(false)
const pending=computed(()=>info.value?.jobs.filter(j=>j.eligible&&(!group.value||j.group===group.value))??[])
function verdict(j:Job){
 if(j.state==='排队中'&&j.details[0]?.skipped)return '本机跳过 · 待人工'
 if(passed(j))return '计分用例全通过'
 if(j.attempt&&j.state==='已完成'&&j.details[0]?.local){
  const failed=j.details.find(d=>d.status!=='通过')
  if(failed)return failed.detail==='无输出'?'无输出':failed.status
 }
 return j.state
}
function passed(j:Job){
 return j.attempt&&j.state==='已完成'&&j.scores?.every((score,i)=>score==null||score===q.value.rubric[i].points)
}
async function assess(batch:Pick<Job,'id'|'ai'|'eligible'|'attempt'>[]){
 if(!batch.length||!confirm('将向 DeepSeek 发送 '+batch.length+' 份答卷的题面、代码、相关评分规则和运行状态，可能产生费用。已排除登记字段，但源码仍可能包含个人信息。已获授权并确认发送？'))return
 busy.value=true
 error.value=''
 stop.value=false
 let n=0
 try{
  for(const job of batch){
   if(stop.value)break
   progress.value='DeepSeek 正在复核 '+(n+1)+' / '+batch.length+' · 答卷 #'+job.attempt
   const r=await api(base+'/ai/'+job.id,'POST',{},props.csrf,undefined,70000)
   job.ai=r.advice
   job.eligible=0
   n++
  }
  await refreshBatch()
  message.value='AI 已复核 '+n+' 份，请到阅卷页核对建议。'
 }catch(e){error.value='AI 批次已停止，已完成 '+n+' 份。原用例分保留。'+String(e)}
 finally{progress.value='';busy.value=false}
}
function add(){
 draft.value.cases.push({rule:0,input:'',expected:sol.value?'PASS':'',points:0,public:false})
}
async function importTests(event:Event){
 const input=event.target as HTMLInputElement
 const file=input.files?.[0]
 input.value=''
 if(!file)return
 busy.value=true
 message.value=error.value=''
 try{
  if(file.size>1024*1024)throw Error('测试文件不能超过 1 MiB')
  const {tests}=JSON.parse(await file.text())
  if(!Array.isArray(tests)||!tests.length||tests.length>64)throw Error('tests 应包含 1 至 64 个测试')
  const sums=q.value.rubric.map(()=>0)
  const cases=tests.map(({rule,points,name,steps,...extra},i)=>{
   const cents=Math.round(points*100)
   if(Object.keys(extra).length||!Number.isInteger(rule)||rule<1||rule>sums.length||
      typeof points!=='number'||!Number.isSafeInteger(cents)||cents<1||cents/100!==points||
      typeof name!=='string'||!name.trim()||!Array.isArray(steps)||!steps.length)
    throw Error('第 '+(i+1)+' 个测试需要名称、评分项序号、正分值和测试步骤')
   sums[rule-1]+=cents
   return {rule:rule-1,points:cents,input:JSON.stringify({name,steps}),expected:'PASS',public:false}
  })
  sums.forEach((n,i)=>{
   const r=q.value.rubric[i]
   if(n&&n!==r.points)throw Error(r.name+' 的测试合计 '+n/100+' 分，应为 '+r.points/100+' 分')
  })
  if(draft.value.cases.some(c=>c.input||c.points)&&!confirm('用导入的测试替换当前草稿中的全部用例？'))return
  draft.value.cases=cases
  message.value='已载入 '+cases.length+' 个测试，共 '+sums.reduce((a,b)=>a+b,0)/100+' 分。请核对后保存版本。'
 }catch(e){error.value='无法导入测试文件。'+String(e)}
 finally{busy.value=false}
}
function edit(){
 draft.value=info.value?JSON.parse(JSON.stringify(info.value.config)):{image:'',memory:512,seconds:10,cases:[]}
 if(props.portable){
  delete draft.value.image
  draft.value.environment ||= ''
 }
 if(!draft.value.cases.length)add()
 editing.value=true
}
async function load(select=false){
 const r=await api(base)
 const old=q.value
 windows.value=r.windows
 aiReady.value=r.ai_ready
 items.value=r.items
 if(old)index.value=Math.max(0,items.value.findIndex(x=>x.exam===old.exam&&x.item===old.item))
 versions.value=r.versions
 if(select||!version.value)id.value=available.value[0]?.[0]??0
 info.value=id.value?await api(base+'/'+id.value):undefined
 await refreshBatch()
}
async function run(op:string,job=0,rows?:unknown){
 if(busy.value)return
 busy.value=true
 message.value=error.value=''
 try{
  if(op==='select'||op==='version'){
   group.value=''
   editing.value=false
   info.value=undefined
   await load(op==='select')
   if(!id.value&&q.value&&!automated(q.value))edit()
   return
  }
  if(op==='create'){
   if(id.value&&!confirm('新版本将替代现有版本，旧任务转为只读，待导入结果将失效。确认继续？'))return
   const config={...draft.value,cases:draft.value.cases.map(c=>({...c,points:c.public?0:c.points}))}
   await api(base,'POST',{exam:q.value.exam,item:q.value.item,config},props.csrf)
   editing.value=false
   await load(true)
   message.value=props.portable?'已冻结新版本。请先验证参考实现。':'用例版本已保存。导出考试包后，请在 ExamJudge 中验证。'
   return
  }
  let imported:number[]=[]
  if(op!=='refresh'){
   const endpoint=base+'/'+id.value
   const protocol=props.portable&&op==='import'?2:undefined
   if(protocol){
    const {preview}=await api(endpoint,'POST',{op:'preview',protocol,rows},props.csrf)
    const lines=preview.map((x:{job:number,state:string,scores:(number|null)[]|null})=>{
     const j=info.value?.jobs.find(t=>t.id===x.job)
     if(!j)throw Error('任务已更新，请刷新后重新选择结果包')
     return identity(j)+' · 第 '+j.round+' 轮 · '+x.state+' · '+points(x.scores)+(j.grade==='已确认'?'（保留确认分）':'')
    })
    if(!confirm([q.value.title+' · '+q.value.item+' · 版本 #'+id.value+'，共 '+lines.length+' 项',...lines,'仅写入判题记录和建议分。确认导入？'].join('\n')))return
   }
   if(props.portable&&op==='dispatch'&&!confirm('任务包可能包含学生源码及隐藏用例输入。请仅交给可信的离线执行端。继续导出？'))return
   const r=await api(endpoint,'POST',{op,group:group.value,job,rows,protocol},props.csrf)
   if(op==='import')imported=r.imported
   if(op==='dispatch'){
    const link=document.createElement('a')
    link.href=URL.createObjectURL(new Blob([JSON.stringify(r)],{type:'application/json'}))
    link.download='tasks-v'+id.value+'-'+Date.now()+'.json'
    link.click()
    setTimeout(()=>URL.revokeObjectURL(link.href),5000)
    message.value='已导出 '+r.tasks.length+' 个任务。请妥善保管，仅交给可信判题机。'
   }else if(op==='queue')message.value='新增 '+r.added+' 份。已排队、未作答或未改模板的答卷已跳过。'
   else if(op==='import')message.value='已导入 '+imported.length+' 项，教师确认分保持不变。'
   else message.value='操作完成'
  }
  await load()
  if(afterImport.value&&imported.length&&aiReady.value)await assess(pending.value.filter(j=>imported.includes(j.id)))
 }catch(e){error.value=String(e)}
 finally{busy.value=false}
}
async function importFile(e:Event){
 const input=e.target as HTMLInputElement,file=input.files?.[0]
 input.value=''
 if(!file)return
 try{
  if(file.size>16*1024*1024)throw Error('结果包超过 16 MiB')
  const data=JSON.parse(await file.text())
  if(props.portable&&(data?.protocol!==2||Object.keys(data).some(k=>!['protocol','rows'].includes(k))))throw Error('请选择本档案任务对应的 v2 结果包，不能导入演练包或旧协议文件')
  if(!Array.isArray(data.rows))throw Error('请使用判题机返回的结果包')
  await run('import',0,data.rows)
 }catch(e){error.value=String(e)}
}
let closed=false
onUnmounted(()=>{closed=true;stop.value=true})
onMounted(()=>run('select'))
async function environment(version?:number){
 return (await api(base+'/environment/'+encodeURIComponent(q.value.language),'POST',{version},props.csrf,undefined,60000)).environment
}
async function detect(){
 busy.value=true;error.value=''
 try{draft.value.environment=await environment()}catch(e){error.value=String(e)}
 finally{busy.value=false}
}
const localReady=computed(()=>props.portable&&windows.value&&(latest.value||!id.value)&&['Java','Python','C','C++','Solidity'].includes(q.value?.language))
type BatchRow={item:string,attempt:number,group:string,student:string,name:string,grade:string,total:number|null,version:number,answered:number,job:number,state:string,reason:string,reference:string,eligible:number,advice:number}
const batchRows=ref<BatchRow[]>([])
const examQuestions=computed(()=>items.value.filter(x=>x.exam===q.value?.exam&&['Solidity','Python','Java','C','C++'].includes(x.language)))
const automaticQuestions=computed(()=>examQuestions.value.filter(automated))
const failures=ref<Record<string,string>>({})
const selectedList=ref('人工处理')
const needsGrade=(r:BatchRow)=>r.answered&&r.grade==='待阅'&&!r.version&&r.total==null
const summary=computed(()=>{
 const manual=[],ai=[],blank=[],reviewed=[],queued=[]
 const scripts=new Set(automaticQuestions.value.map(x=>x.item))
 const paused=new Set(examQuestions.value.filter(x=>versions.value.find(v=>v[1]===x.exam&&v[2]===x.item)?.[4]).map(x=>x.item))
 for(const row of batchRows.value){
  const entry=(reason:string)=>({...row,reason})
  if(row.grade==='已确认'){
   if(row.advice)reviewed.push(entry('已有 AI 建议，请核对'))
   else if(row.eligible)ai.push(entry('部分或全部测试未通过，已按通过项计分'))
  }else if(!row.answered)blank.push(entry('未作答或未修改模板'))
  else if(!needsGrade(row))manual.push(entry(row.grade+' · 保留已有批改'))
  else if(!scripts.has(row.item))manual.push(entry('未附带题库测试，请单题处理'))
  else if(paused.has(row.item))manual.push(entry('判题已暂停'))
  else if(failures.value[row.item])manual.push(entry(failures.value[row.item]))
  else if(['验证失败','待重试'].includes(row.reference))manual.push(entry('参考答案'+row.reference))
  else if(row.state==='待重试')manual.push(entry(row.reason||'运行异常'))
  else if(row.eligible)ai.push(entry('测试未全部通过'))
  else if(row.state==='已完成'||row.state==='已派发')manual.push(entry('请检查任务记录'))
  else queued.push(entry('等待本机判题'))
 }
 return {'人工处理':manual,'可 AI 复核':ai,'AI 已建议':reviewed,'未作答':blank,'待判题':queued}
})
const selectedRows=computed(()=>summary.value[selectedList.value as keyof typeof summary.value]??[])
async function refreshBatch(){
 if(props.portable&&examQuestions.value.length)batchRows.value=await api(base+'/batch/'+q.value.exam,'GET',undefined,undefined,undefined,60000)
 else batchRows.value=[]
}
function frozenConfig(question:Question,environment:string){
 if(question.test_cases?.length)return {environment,cases:question.test_cases.map(t=>({...t,public:false})),seconds:3,memory:512}
 const cases=question.rubric.map((r,rule)=>({rule,points:r.points,input:question.contract_test!.rules[rule],expected:'PASS',public:false}))
 return {environment,cases,seconds:20,memory:768}
}
async function openQuestion(item:string){
 index.value=items.value.findIndex(x=>x.exam===q.value.exam&&x.item===item)
 await run('select')
}
async function gradeExam(){
 if(busy.value||!automaticQuestions.value.length)return
 busy.value=true;stop.value=false;message.value=error.value='';failures.value={}
 let done=0,blocked=0
 try{
  progress.value='正在核对本场答卷'
  await load(true)
  const questions=automaticQuestions.value
  const todo=questions.map(question=>({question,attempts:new Set(batchRows.value.filter(r=>r.item===question.item&&needsGrade(r)).map(r=>r.attempt))})).filter(x=>x.attempts.size)
  const total=todo.reduce((n,x)=>n+x.attempts.size,0)
  const post=(path:string,data:unknown)=>api(base+path,'POST',data,props.csrf,undefined,4500000)
  const environments=new Map<string,Promise<string>>()
  for(const [i,{question,attempts}] of todo.entries()){
   if(stop.value||closed)break
   const {item,exam}=question
   const label=question.language+' 题 '+(i+1)+' / '+todo.length+' · '+item
   progress.value=label+' · 验证参考答案'
   try{
    const v=versions.value.find(v=>v[1]===exam&&v[2]===item)
    if(v?.[4])throw Error('判题已暂停')
    if(!environments.has(question.language))environments.set(question.language,post('/environment/'+encodeURIComponent(question.language),{}).then(r=>r.environment))
    const env=await environments.get(question.language)!
    if(stop.value||closed)break
    let vid=v?.[0]
    let detail:Detail|undefined=vid?await api(base+'/'+vid):undefined
    if(stop.value||closed)break
    if(!detail||detail.config.environment!==env){
     vid=(await post('',{exam,item,config:frozenConfig(question,env)})).id
     detail=await api(base+'/'+vid) as Detail
    }
    const endpoint='/'+vid
    const step=(j:Job)=>post('/local/'+vid,{job:j.id})
    const reference=detail.jobs.find(j=>!j.attempt)
    if(!reference)throw Error('缺少参考验证任务')
    if(closed||stop.value)break
    if(reference.state==='排队中'){
     const result=await step(reference)
     if(result.state!=='已完成')throw Error(result.error||'参考答案验证失败')
    }else if(reference.state!=='已完成'||!reference.details[0]?.local)throw Error('请先重试参考验证')
    if(closed||stop.value)break
    await post(endpoint,{op:'queue'})
    const {jobs}:Detail=await api(base+endpoint)
    const seen=new Set<number>()
    for(const j of jobs){
     if(stop.value||closed)break
     if(!j.attempt||!attempts.has(j.attempt)||seen.has(j.attempt))continue
     seen.add(j.attempt)
     if(j.state!=='排队中'){blocked++;continue}
     progress.value=label+' · 本轮 '+(done+blocked+1)+' / '+total+' · '+identity(j)
     const result=await step(j)
     if(result.state==='已完成')done++
     else blocked++
    }
   }catch(e){
    failures.value[item]=String(e)
    blocked=total-done-todo.slice(i+1).reduce((n,x)=>n+x.attempts.size,0)
   }
  }
  message.value=(stop.value?'已停止':'整卷判题结束')+' · 新完成 '+done+' 份，未完成 '+(total-done)+' 份。已有成绩保留。'
 }catch(e){error.value=String(e)}
 finally{
  if(!closed)try{
   await load(true)
   selectedList.value=Object.entries(summary.value).find(([,rows])=>rows.length)?.[0]??'人工处理'
  }catch(e){error.value=String(e)}
  progress.value='';busy.value=false
 }
}
async function automatic(){
 if(busy.value||!q.value)return
 delete failures.value[q.value.item]
 busy.value=true;stop.value=false;message.value=error.value=''
 let done=0,skipped=0
 try{
  progress.value='正在核对本机工具链'
  const env=await environment(id.value||undefined)
  if(!info.value&&automated(q.value)){
   if(stop.value||closed)return
   await api(base,'POST',{exam:q.value.exam,item:q.value.item,config:frozenConfig(q.value,env)},props.csrf)
   await load(true)
  }
  if(!info.value)throw Error('缺少本机用例版本')
  const ref=info.value.jobs.find(j=>!j.attempt)
  if(closed||stop.value)return
  if(info.value.config.environment!==env||(version.value?.[3]&&!ref?.details[0]?.local)){
   if(!confirm('将沿用当前用例，在本机新建 Windows 版本并验证参考答案。旧版本转为只读，未导入结果将失效。继续？'))return
   await api(base,'POST',{exam:q.value.exam,item:q.value.item,config:{...info.value.config,image:undefined,environment:env}},props.csrf)
   await load(true)
  }
  if(stop.value||closed)return
  const endpoint=base+'/'+id.value
  async function step(job:number){
   const r=await api(base+'/local/'+id.value,'POST',{job},props.csrf,undefined,4500000)
   if(r.error)throw Error(r.error+'。后续任务已停止，本项未给分。')
   if(r.skipped)return false
   if(r.state!=='已完成')throw Error('参考答案未通过全部用例，请检查执行记录和测试数据。')
   return true
  }
  if(!version.value?.[3]){
   const task=info.value.jobs.find(j=>!j.attempt)
   if(task?.state!=='排队中')throw Error('参考任务未排队，请先重试或撤回重派。')
   progress.value='正在隔离验证参考答案'
   await step(task.id)
  }
  if(!stop.value&&!closed){
   await api(endpoint,'POST',{op:'queue',group:group.value},props.csrf)
   await load()
   const batch=info.value.jobs.filter(j=>j.attempt&&j.state==='排队中'&&(!group.value||j.group===group.value)).reverse()
   for(const [i,j] of batch.entries()){
    if(stop.value||closed)break
    progress.value='本机判题 '+(i+1)+' / '+batch.length+' · '+identity(j)
    if(await step(j.id))done++
    else skipped++
   }
  }
  message.value=(stop.value?'已停止':'本轮结束')+' · 完成 '+done+' 份，跳过 '+skipped+' 份。'+(skipped?'未匹配可信样例的答卷未给分，请人工核对。':automated(q.value)?'首次判分已写入待阅项，原有评分保留。':'请在阅卷页确认分数。')
 }catch(e){error.value=String(e)}
 finally{
  if(!closed)try{await load()}catch(e){error.value=String(e)}
  progress.value='';busy.value=false
 }
}
</script>
<template>
 <h1>{{portable?'档案判题':'编程题测试用例'}}</h1>
 <p v-if="portable&&automated(q)">使用本档案冻结的测试和分值，在隔离环境中运行已交卷的程序。首次判分只写入未处理的待阅项，重判不会覆盖已有成绩。</p>
 <p v-else-if="portable">只处理本档案已交卷的编程题。未附题库测试的题目仅运行内置可信样例，建议分需在「阅卷」中确认。</p>
 <p v-else>可在此配置用例，随考试包交给 ExamJudge 验证和判题。</p>
 <p role="alert" v-if="error" class="warn">{{error}}</p><p role="status" v-if="message">{{message}}</p>
 <p v-if="progress" role="status">{{progress}}　<button class="alt" @click="stop=true" :disabled="stop">本份完成后停止</button></p>
 <div :inert="busy">
 <section v-if="portable&&examQuestions.length" data-testid="exam-batch">
  <nav>
   <button :disabled="!windows||!automaticQuestions.length||busy" @click="gradeExam">一键判全部编程题</button>
   <b>{{q.title}} · 全部班级 · {{automaticQuestions.length}} / {{examQuestions.length}} 题有题库测试</b>
  </nav>
  <p>按学生实际抽到的题目判分，跳过已处理的成绩。离开本页后停止派发，再次点击可继续。AI 复核需另行确认。</p>
  <nav>
   <button v-for="(rows,label) in summary" :key="label" :class="{alt:selectedList!==label}" :aria-pressed="selectedList===label" @click="selectedList=label">{{label}}（{{rows.length}}）</button>
  </nav>
  <template v-if="selectedList==='可 AI 复核'&&selectedRows.length">
   <button v-if="aiReady" @click="assess(selectedRows.map(r=>({id:r.job,attempt:r.attempt,ai:null,eligible:1})))">AI 复核本场标记项</button>
   <p v-else>AI 未启用，可在阅卷页人工核对。当前按已通过的测试计分。</p>
  </template>
  <div v-if="selectedRows.length" class="review-list"><table>
   <thead><tr><th>题目</th><th>班级 · 学号 · 姓名</th><th>得分</th><th>{{selectedList}}</th></tr></thead>
   <tbody><tr v-for="r in selectedRows" :key="r.attempt+'-'+r.item">
    <td><button class="alt" @click="openQuestion(r.item)">{{r.item}}</button></td>
    <td>{{r.group}} · {{r.student}} · {{r.name}}</td>
    <td>{{r.total==null?'—':r.total/100}}</td><td>{{r.reason}}</td>
   </tr></tbody>
  </table></div>
  <p v-else>暂无{{selectedList}}项。</p>
 </section>
 <section>
  <nav>
   <select aria-label="判题题目" v-model="index" @change="run('select')"><option v-for="(x,i) in items" :key="i" :value="i">#{{x.exam}} {{x.title}} · {{x.item}} · {{x.language}}</option></select>
   <select v-if="available.length" aria-label="用例版本" v-model="id" @change="run('version')"><option v-for="v in available" :key="v[0]" :value="v[0]">版本 #{{v[0]}} · {{v[3]?'验证通过':'待验证'}}</option></select>
   <button class="alt" @click="run('refresh')">{{portable?'刷新任务':'刷新用例'}}</button>
   <button v-if="q&&!editing&&!automated(q)" @click="edit">新建用例版本</button>
  </nav>
  <p v-if="!q">{{portable?'本档案没有可判题的编程题，请返回阅卷。':'请先用含分项评分的编程题创建考试草稿。'}}</p>
  <template v-else>
   <b>{{q.prompt}}</b>
   <details v-if="q.contract_test" :key="q.exam+'-'+q.item">
    <summary>教师测试文件　{{q.contract_test.filename}}</summary>
    <p>合约 {{q.contract_test.target}}　Solidity {{q.compiler}}　评分项 {{q.contract_test.rules.join('、')}}</p>
    <p>仅在 ExamJudge 启动本机判题时运行，先验证参考答案，再测试学生合约。</p>
    <pre style="white-space:pre-wrap;overflow-wrap:anywhere" data-testid="contract-test">{{q.contract_test.source}}</pre>
   </details>
   <details v-if="q.test_cases?.length">
    <summary>教师测试用例 · {{q.language}} · {{q.test_cases.length}} 组</summary>
    <table><thead><tr><th>评分项</th><th>输入</th><th>预期输出</th><th>分值</th></tr></thead>
    <tbody><tr v-for="(t,i) in q.test_cases" :key="i"><td>{{q.rubric[t.rule].name}}</td><td><pre>{{t.input}}</pre></td><td><pre>{{t.expected}}</pre></td><td>{{t.points/100}}</td></tr></tbody></table>
   </details>
   <div v-if="automated(q)">
    <p v-if="q.contract_test">Hardhat 测试　{{q.contract_test.filename}}　共 {{q.contract_test.rules.length}} 项</p>
    <button v-if="localReady&&!info" @click="automatic">验证并开始本机判题</button>
   </div>
   <p>{{q.rubric.map(r=>r.name+' '+r.points/100+' 分').join('　·　')}}</p>
   <details v-if="info"><summary>查看冻结用例与环境</summary><pre>{{JSON.stringify(info.config,null,2)}}</pre></details>
  </template>
 </section>
 <section v-if="editing&&q">
  <h2>验证配置</h2>
  <template v-if="sol">
   <label>导入单合约测试文件（JSON）<input type="file" accept=".json" @change="importTests"></label>
   <p>每个测试重新部署，通过后计入该测试的分值。每项序号从 1 开始。当前仅运行内置可信样例。五文件项目仍使用 deploy、register、task、permission、redeem、event。</p>
   <details><summary>测试文件示例</summary><pre v-pre>{"tests":[{"rule":1,"points":5,"name":"检查初始值","steps":[{"op":"read","method":"value()","equals":0}]}]}</pre></details>
  </template>
  <template v-if="portable">
   <label>Windows 执行环境版本摘要<input v-model.trim="draft.environment" maxlength="64" placeholder="64 位小写十六进制"></label>
   <p>更换环境后需重新验证参考任务。<button v-if="localReady" class="alt" @click="detect">检测本机环境</button></p>
  </template>
  <label v-else>可信镜像 ID（完整 SHA-256，不含 sha256: 前缀）<input v-model.trim="draft.image" maxlength="64"></label>
  <div class="line">
   <label>单例限时（秒）<input v-model.number="draft.seconds" type="number" min="1" max="60"></label>
   <label>内存（MiB）<input v-model.number="draft.memory" type="number" min="128" max="2048"></label>
  </div>
  <p>各项权重之和应等于该项满分。公开样例仅作验证，不计分。学生可见的样例请另填在题面中。未分配的项目由教师评分。</p>
  <article v-for="(c,i) in draft.cases" :key="i">
   <div class="line"><b>用例 {{i+1}}</b>
    <select aria-label="对应评分项" v-model="c.rule"><option v-for="(r,k) in q.rubric" :key="k" :value="k">{{r.name}} / {{r.points/100}} 分</option></select>
    <label>权重（分）<input type="number" step="0.01" min="0" :value="c.public?0:c.points/100" :disabled="c.public" @change="c.points=Math.round(Number(($event.target as HTMLInputElement).value)*100)"></label>
    <label><input type="checkbox" v-model="c.public"> 公开样例</label>
    <button class="alt" @click="draft.cases.splice(i,1)">移除</button>
   </div>
   <div class="pair"><label>{{sol?'测试步骤或断言组编号':'输入'}}<textarea v-model="c.input" :rows="sol?4:2"/></label><label>预期输出<textarea :readonly="sol" v-model="c.expected" rows="2"/></label></div>
  </article>
  <nav><button class="alt" @click="add">添加用例</button><button @click="run('create')">{{portable?'冻结并创建验证任务':'保存用例版本'}}</button><button v-if="info" class="alt" @click="editing=false">取消</button></nav>
 </section>
 <section v-if="portable&&info&&version&&!editing">
  <div class="line"><h2>任务记录 · {{version[4]?'已暂停':version[3]?'可批量判题':'等待参考验证'}}</h2>
   <button v-if="latest" class="alt" @click="run(version[4]?'resume':'pause')">{{version[4]?'继续派发':'暂停派发'}}</button>
  </div>
  <details><summary>涉及 {{info.affected.length}} 份已交答卷</summary><p v-for="a in info.affected" :key="a[0]">{{a[1]}} · #{{a[0]}} {{a[2]?'':'未作答或未改模板，请人工复核'}}</p></details>
  <nav>
   <select aria-label="判题班级" v-model="group"><option value="">全部班级</option><option v-for="g in new Set(info.affected.map(a=>a[1]))" :key="g">{{g}}</option></select>
   <label><input type="checkbox" v-model="exceptions"> 仅看异常和未返回</label>
   <button v-if="localReady" :disabled="version[4]" @click="automatic">开始本机判题</button>
   <button v-if="latest&&version[3]" class="alt" @click="run('queue')">按班级加入队列</button>
  </nav>
  <p v-if="localReady&&sol">每份答卷使用独立内存链，测试项之间恢复链上状态，结束后销毁。</p>
  <p v-if="localReady">本机判题会先验证参考答案，再按所选班级逐份执行。每份独立保存，离开页面后不再启动下一份。无需手动交换任务文件。</p>
  <article v-if="latest&&version[3]">
   <h3>先运行，再由 DeepSeek 复核</h3>
   <p>计分用例全过直接保留用例分。系统故障先重试。只复核当前班级未通过的计分项，保留已有成绩和教师改分。</p>
   <p v-if="!aiReady">AI 未启用。本机设置 DEEPSEEK_API_KEY 后重启程序即可启用。仍可人工阅卷。</p>
   <nav v-else>
    <label><input type="checkbox" v-model="afterImport"> 导入后提示复核本批未通过项</label>
    <button :disabled="!pending.length" @click="assess(pending)">AI 复核未通过答卷（{{pending.length}}）</button>
   </nav>
  </article>
  <details v-if="latest&&!automated(q)" :open="!localReady" class="exchange"><summary>手动交换任务与结果文件</summary>
  <nav>
   <button :disabled="version[4]||!info.jobs.some(j=>j.state==='排队中')" @click="run('dispatch')">导出下一批任务</button>
   <label>导入可信结果包<input type="file" accept=".json" @change="importFile"></label>
  </nav></details>
  <p v-if="!latest">历史版本只读。</p>
  <table><thead><tr><th>答卷 / 轮次</th><th>状态</th><th>{{automated(q)?'判题分':'建议分'}}</th><th>逐例结果</th><th>操作</th></tr></thead>
   <tbody><tr v-for="j in jobs" :key="j.id">
    <td>{{portable?identity(j):j.attempt?j.group+' #'+j.attempt:'参考验证'}} · 第 {{j.round}} 轮
     <small v-if="portable&&j.grade==='已确认'"> · 已确认，保留已有成绩</small></td>
    <td>{{verdict(j)}}<p v-if="j.ai">AI 已复核</p></td><td>{{points(j.scores)}}</td>
    <td><details><summary>{{j.details.length}} 项</summary><p v-for="(d,i) in j.details" :key="i">{{i+1}} · {{d.status}} {{d.detail}}
     <small v-if="automated(q)&&d.awarded!=null&&info.config.cases[i]"> · {{d.awarded/100}} / {{info.config.cases[i].points/100}} 分</small>
     <small v-if="d.build"><br>编译 · {{phase(d.build)}}</small>
     <small v-if="d.link"><br>链接 · {{phase(d.link)}}</small>
     <small v-if="d.run"><br>运行 · {{phase(d.run)}}</small>
    </p><small>{{new Date(j.updated*1000).toLocaleString()}}</small><p v-for="a in j.ai" :key="a.rule">AI · {{q.rubric[a.rule].name}} {{a.cents/100}} 分 · {{a.reason}}</p></details></td>
    <td><template v-if="latest&&info.jobs.find(x=>x.attempt===j.attempt)?.id===j.id">
     <button v-if="j.eligible&&aiReady" @click="assess([j])">AI 复核</button>
     <button v-if="['待重试','验证失败','已派发'].includes(j.state)" class="alt" @click="run('retry',j.id)">{{j.state==='已派发'?'撤回并重试':'重试'}}</button>
     <button v-else-if="j.attempt&&j.state==='已完成'" class="alt" @click="run('rejudge',j.id)">重判</button>
    </template></td>
   </tr></tbody>
  </table>
 </section>
 </div>
</template>
<style scoped>
.review-list{max-height:42vh;overflow:auto}.review-list thead{position:sticky;top:0;background:white;z-index:1}
.exchange{margin:16px 0}.exchange summary{color:#17695c;cursor:pointer}article{border-top:1px solid #dae3e7}.pair{display:grid;grid-template-columns:1fr 1fr;gap:16px}
input[type=checkbox]{display:inline;width:auto}select{max-width:100%}td{overflow-wrap:anywhere}
</style>

<script setup lang="ts">
import {ref,computed,onMounted,onUnmounted} from 'vue'
import {api} from './api'
const props=defineProps<{csrf:string,portable?:boolean,prefix?:string}>()
type Question={exam:number,item:string,title:string,prompt:string,language:string,rubric:{name:string,points:number}[]}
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
async function assess(batch:Job[]){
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
  message.value='AI 已复核 '+n+' 份，请到阅卷页核对建议。'
 }catch(e){error.value='AI 批次已停止，已完成 '+n+' 份。原用例分保留。'+String(e)}
 finally{progress.value='';busy.value=false}
}
function add(){
 draft.value.cases.push({rule:0,input:'',expected:sol.value?'PASS':'',points:0,public:false})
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
   if(!id.value&&q.value)edit()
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
async function automatic(){
 if(!info.value||busy.value)return
 busy.value=true;stop.value=false;message.value=error.value=''
 let done=0,skipped=0
 try{
  progress.value='正在核对本机工具链'
  const env=await environment(id.value)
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
  message.value=(stop.value?'已停止':'本轮结束')+' · 完成 '+done+' 份，跳过 '+skipped+' 份。'+(skipped?'未匹配可信样例的答卷未给分，请人工核对。':'请在阅卷页确认分数。')
 }catch(e){error.value=String(e)}
 finally{
  if(!closed)try{await load()}catch(e){error.value=String(e)}
  progress.value='';busy.value=false
 }
}
</script>
<template>
 <h1>{{portable?'档案判题':'编程题测试用例'}}</h1>
 <p v-if="portable">只处理本档案已交卷的编程题。本机联调只运行与内置可信样例一致的程序，其他源码不会运行。建议分需在「阅卷」中确认，重判保留教师分。</p>
 <p v-else>可在此配置用例，随考试包交给 ExamJudge 验证和判题。</p>
 <p role="alert" v-if="error" class="warn">{{error}}</p><p role="status" v-if="message">{{message}}</p>
 <p v-if="progress" role="status">{{progress}}　<button class="alt" @click="stop=true" :disabled="stop">本份完成后停止</button></p>
 <div :inert="busy">
 <section>
  <nav>
   <select aria-label="判题题目" v-model="index" @change="run('select')"><option v-for="(x,i) in items" :key="i" :value="i">#{{x.exam}} {{x.title}} · {{x.item}} · {{x.language}}</option></select>
   <select v-if="available.length" aria-label="用例版本" v-model="id" @change="run('version')"><option v-for="v in available" :key="v[0]" :value="v[0]">版本 #{{v[0]}} · {{v[3]?'验证通过':'待验证'}}</option></select>
   <button class="alt" @click="run('refresh')">{{portable?'刷新任务':'刷新用例'}}</button>
   <button v-if="q&&!editing" @click="edit">新建用例版本</button>
  </nav>
  <p v-if="!q">{{portable?'本档案没有可判题的编程题，请返回阅卷。':'请先用含分项评分的编程题创建考试草稿。'}}</p>
  <template v-else>
   <b>{{q.prompt}}</b>
   <p>{{q.rubric.map(r=>r.name+' '+r.points/100+' 分').join('　·　')}}</p>
   <details v-if="info"><summary>查看冻结用例与环境</summary><pre>{{JSON.stringify(info.config,null,2)}}</pre></details>
  </template>
 </section>
 <section v-if="editing&&q">
  <h2>验证配置</h2>
  <p v-if="sol&&portable">单合约 Box 使用 storage。五文件积分项目依次使用 deploy、register、task、permission、redeem、event。每组重新部署，预期均为 PASS。</p>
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
   <div class="pair"><label>{{sol?'断言组编号':'输入'}}<textarea v-model="c.input" rows="2"/></label><label>预期输出<textarea :readonly="sol" v-model="c.expected" rows="2"/></label></div>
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
  <p v-if="localReady&&sol">每个断言组使用独立的内存链，结束即销毁。仅保留判题记录，不保留部署、交易和账户。权限或回滚断言失败只影响所在组。</p>
  <p v-if="localReady">本机判题会先验证参考答案，再按所选班级逐份执行。每份独立保存，离开页面后不再启动下一份。无需手动交换任务文件。</p>
  <article v-if="latest&&version[3]">
   <h3>先运行，再由 DeepSeek 复核</h3>
   <p>计分用例全过直接保留用例分。系统故障先重试。只复核当前班级未通过的计分项，跳过已确认成绩。</p>
   <p v-if="!aiReady">AI 未启用。本机设置 DEEPSEEK_API_KEY 后重启程序即可启用。仍可人工阅卷。</p>
   <nav v-else>
    <label><input type="checkbox" v-model="afterImport"> 导入后提示复核本批未通过项</label>
    <button :disabled="!pending.length" @click="assess(pending)">AI 复核未通过答卷（{{pending.length}}）</button>
   </nav>
  </article>
  <details v-if="latest" :open="!localReady" class="exchange"><summary>手动交换任务与结果文件</summary>
  <nav>
   <button :disabled="version[4]||!info.jobs.some(j=>j.state==='排队中')" @click="run('dispatch')">导出下一批任务</button>
   <label>导入可信结果包<input type="file" accept=".json" @change="importFile"></label>
  </nav></details>
  <p v-else>历史版本只读。</p>
  <table><thead><tr><th>答卷 / 轮次</th><th>状态</th><th>建议分</th><th>逐例结果</th><th>操作</th></tr></thead>
   <tbody><tr v-for="j in jobs" :key="j.id">
    <td>{{portable?identity(j):j.attempt?j.group+' #'+j.attempt:'参考验证'}} · 第 {{j.round}} 轮
     <small v-if="portable&&j.grade==='已确认'"> · 已确认，保留教师分</small></td>
    <td>{{verdict(j)}}<p v-if="j.ai">AI 已复核</p></td><td>{{points(j.scores)}}</td>
    <td><details><summary>{{j.details.length}} 项</summary><p v-for="(d,i) in j.details" :key="i">{{i+1}} · {{d.status}} {{d.detail}}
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
.exchange{margin:16px 0}.exchange summary{color:#17695c;cursor:pointer}article{border-top:1px solid #dae3e7}.pair{display:grid;grid-template-columns:1fr 1fr;gap:16px}
input[type=checkbox]{display:inline;width:auto}select{max-width:100%}td{overflow-wrap:anywhere}
</style>

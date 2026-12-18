<script setup lang="ts">
import {ref,computed,onMounted} from 'vue'
import {api} from './api'
const props=defineProps<{csrf:string}>()
type Question={exam:number,item:string,title:string,prompt:string,language:string,rubric:{name:string,points:number}[]}
type Version=[number,number,string,boolean,boolean]
type Job={eligible:number,ai:{rule:number,cents:number,reason:string}[]|null,id:number,attempt:number|null,group:string,round:number,state:string,details:{status:string,detail:string,awarded:number}[],scores:(number|null)[]|null,updated:number,digest:string}
type Case={rule:number,input:string,expected:string,points:number,public:boolean}
type Config={image:string,memory:number,seconds:number,cases:Case[]}
type Detail={config:Config,jobs:Job[],affected:[number,string,boolean][]}
const base='/admin/api/judge'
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
 if(!draft.value.cases.length)add()
 editing.value=true
}
async function load(select=false){
 const r=await api(base)
 const old=q.value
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
   message.value='版本已冻结。请导出参考验证任务，在独立判题机验证后导回结果。'
   return
  }
  let imported:number[]=[]
  if(op!=='refresh'){
   const r=await api(base+'/'+id.value,'POST',{op,group:group.value,job,rows},props.csrf)
   if(op==='import')imported=r.imported
   if(op==='dispatch'){
    const link=document.createElement('a')
    link.href=URL.createObjectURL(new Blob([JSON.stringify(r)],{type:'application/json'}))
    link.download='tasks-v'+id.value+'-'+Date.now()+'.json'
    link.click()
    setTimeout(()=>URL.revokeObjectURL(link.href),5000)
    message.value='已导出 '+r.tasks.length+' 个任务。请妥善保管，仅交给可信判题机。'
   }else if(op==='queue')message.value='新增 '+r.added+' 份。已排队、未作答或未改模板的答卷已跳过。'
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
  if(!Array.isArray(data.rows))throw Error('请使用判题机返回的结果包')
  await run('import',0,data.rows)
 }catch(e){error.value=String(e)}
}
onMounted(()=>run('select'))
</script>
<template>
 <h1>批量判题</h1>
 <p>在独立判题机离线执行。仅处理已交卷源码，建议分须在「阅卷」核对后确认。未部署时可继续人工批改。</p>
 <p role="alert" v-if="error" class="warn">{{error}}</p><p role="status" v-if="message">{{message}}</p>
 <p v-if="progress" role="status">{{progress}}　<button class="alt" @click="stop=true" :disabled="stop">本份完成后停止</button></p>
 <div :inert="busy">
 <section>
  <nav>
   <select aria-label="判题题目" v-model="index" @change="run('select')"><option v-for="(x,i) in items" :key="i" :value="i">#{{x.exam}} {{x.title}} · {{x.item}} · {{x.language}}</option></select>
   <select v-if="available.length" aria-label="用例版本" v-model="id" @change="run('version')"><option v-for="v in available" :key="v[0]" :value="v[0]">版本 #{{v[0]}} · {{v[3]?'验证通过':'待验证'}}</option></select>
   <button class="alt" @click="run('refresh')">刷新任务</button>
   <button v-if="q&&!editing" @click="edit">新建用例版本</button>
  </nav>
  <p v-if="!q">请先用含分项评分的编程题创建考试草稿。</p>
  <template v-else>
   <b>{{q.prompt}}</b>
   <p>{{q.rubric.map(r=>r.name+' '+r.points/100+' 分').join('　·　')}}</p>
   <details v-if="info"><summary>查看冻结用例与环境</summary><pre>{{JSON.stringify(info.config,null,2)}}</pre></details>
  </template>
 </section>
 <section v-if="editing&&q">
  <h2>验证配置</h2>
  <label>可信镜像 ID（完整 SHA-256，不含 sha256: 前缀）<input v-model.trim="draft.image" maxlength="64"></label>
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
  <nav><button class="alt" @click="add">添加用例</button><button @click="run('create')">冻结并创建验证任务</button><button v-if="info" class="alt" @click="editing=false">取消</button></nav>
 </section>
 <section v-if="info&&version&&!editing">
  <div class="line"><h2>任务记录 · {{version[4]?'已暂停':version[3]?'可批量判题':'等待参考验证'}}</h2>
   <button v-if="latest" class="alt" @click="run(version[4]?'resume':'pause')">{{version[4]?'继续派发':'暂停派发'}}</button>
  </div>
  <details><summary>涉及 {{info.affected.length}} 份已交答卷</summary><p v-for="a in info.affected" :key="a[0]">{{a[1]}} · #{{a[0]}} {{a[2]?'':'未作答或未改模板，请人工复核'}}</p></details>
  <nav>
   <select aria-label="判题班级" v-model="group"><option value="">全部班级</option><option v-for="g in new Set(info.affected.map(a=>a[1]))" :key="g">{{g}}</option></select>
   <label><input type="checkbox" v-model="exceptions"> 仅看异常和未返回</label>
   <button v-if="latest&&version[3]" @click="run('queue')">按班级加入队列</button>
  </nav>
  <article v-if="latest&&version[3]">
   <h3>先运行，再由 DeepSeek 复核</h3>
   <p>计分用例全过直接保留用例分。系统故障先重试。只复核当前班级未通过的计分项，跳过已确认成绩。</p>
   <p v-if="!aiReady">AI 未启用。教师机设置 DEEPSEEK_API_KEY 后重启程序即可启用。仍可人工阅卷。</p>
   <nav v-else>
    <label><input type="checkbox" v-model="afterImport"> 导入后提示复核本批未通过项</label>
    <button :disabled="!pending.length" @click="assess(pending)">AI 复核未通过答卷（{{pending.length}}）</button>
   </nav>
  </article>
  <nav v-if="latest">
   <button :disabled="version[4]||!info.jobs.some(j=>j.state==='排队中')" @click="run('dispatch')">导出下一批任务</button>
   <label>导入可信结果包<input type="file" accept=".json" @change="importFile"></label>
  </nav>
  <p v-else>历史版本只读。</p>
  <table><thead><tr><th>答卷 / 轮次</th><th>状态</th><th>建议分</th><th>逐例结果</th><th>操作</th></tr></thead>
   <tbody><tr v-for="j in jobs" :key="j.id">
    <td>{{j.attempt?j.group+' #'+j.attempt:'参考验证'}} · 第 {{j.round}} 轮</td>
    <td>{{passed(j)?'计分用例全通过':j.state}}<p v-if="j.ai">AI 已复核</p></td><td>{{j.scores?.map(n=>n==null?'人工':n/100).join(' / ')??'—'}}</td>
    <td><details><summary>{{j.details.length}} 项</summary><p v-for="(d,i) in j.details" :key="i">{{i+1}} · {{d.status}} {{d.detail}}</p><small>{{new Date(j.updated*1000).toLocaleString()}}</small><p v-for="a in j.ai" :key="a.rule">AI · {{q.rubric[a.rule].name}} {{a.cents/100}} 分 · {{a.reason}}</p></details></td>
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
article{border-top:1px solid #dae3e7}.pair{display:grid;grid-template-columns:1fr 1fr;gap:16px}
input[type=checkbox]{display:inline;width:auto}select{max-width:100%}td{overflow-wrap:anywhere}
</style>

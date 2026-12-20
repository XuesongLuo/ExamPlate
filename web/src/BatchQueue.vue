<script setup lang="ts">
import {computed,ref,onMounted,onUnmounted} from 'vue'
import Grading from './Grading.vue'
import {api} from './api'
const props=defineProps<{csrf:string}>()
const states={Idle:'未开始',Running:'运行中',Pausing:'本题完成后暂停',Stopping:'正在终止进程并清理',Paused:'已暂停',Stopped:'已停止',Retry:'待重试',Done:'已完成'}
type Phase={status:string,ms:number,exit:number|null,processes:number,isolated:boolean}
type Evidence={version?:string,error?:string,build?:Phase,link?:Phase,cases?:{phase:Phase,status:string,actual:string,expected:string}[]}
type Attempt={evidence?:Evidence,index:number,start:number,end:number|null,result:string}
type Manifest={schema:number,host:string,engine:string,tasks:{language:string,source:string,cases:string}[],tools:Record<string,{names:string[],files:number,hash:string}>}
type Batch={version?:string,manifest?:Manifest,real:boolean,phase?:string,running?:boolean,id:string,state:keyof typeof states,total:number,done:number,history:Attempt[],languages:string[],fault:string|null,elapsed:number,eta:number|null,error:string|null,invalid:boolean}
const batch=ref<Batch>(),busy=ref(false),error=ref(''),failedOnly=ref(false)
const active=computed(()=>batch.value?.state==='Running'||batch.value?.state==='Pausing'||batch.value?.state==='Stopping')
const last=computed(()=>batch.value?.history.at(-1))
const rows=computed(()=>[...(batch.value?.history??[])].reverse().filter(a=>!failedOnly.value||(a.result&&!['通过','编译通过'].includes(a.result))))
const titles=['两组加法','输出后不退出','错误答案','语法错误','两组加法','两组加法','两组加法','ABI 与字节码']
const subject=(i:number)=>batch.value?.real?titles[i]:'答卷 '+String(Math.floor(i/2)+1).padStart(2,'0')+' · 第 '+(i%2+1)+' 题'
const lang=(i:number)=>batch.value?.languages[batch.value.real?i:i%5]
const duration=(ms:number)=>ms<60000?Math.ceil(ms/1000)+' 秒':Math.floor(ms/60000)+' 分 '+Math.floor(ms%60000/1000)+' 秒'
let timer:number,version=0,closed=false
async function refresh(){
 const v=version
 try{
  const data=await api('/studio/queue')
  if(v===version){batch.value=data;if(error.value.startsWith('读取失败'))error.value=''}
 }catch(e){if(v===version)error.value='读取失败，将自动重试。'+String(e)}
 finally{if(!closed&&v===version)timer=window.setTimeout(refresh,active.value?200:1500)}
}
async function act(action:string){
 if(!batch.value||busy.value)return
 if(action==='archive'&&!confirm('归档当前记录并返回批次选择？归档后无法继续本批。'))return
 if(action==='stop'&&!confirm('停止演练？当前未完成题将中止，已完成结果会保留。'))return
 busy.value=true;error.value='';version++;clearTimeout(timer)
 try{
  batch.value=await api('/studio/queue/'+action,'POST',{id:batch.value.id},props.csrf)
  if(['start','fixtures','archive'].includes(action))failedOnly.value=false
 }catch(e){error.value=e instanceof Error?e.message:String(e)}
 finally{busy.value=false;if(!closed)void refresh()}
}
onMounted(refresh)
onUnmounted(()=>{closed=true;version++;clearTimeout(timer)})
</script>
<template>
<div class="batch">
 <h1>批量判题演练</h1>
 <p v-if="batch?.real">内置实测 · 8 个样例。逐项调用本机工具链，包含预设的超时、错误答案和语法错误。Solidity 只编译，不部署。</p>
 <p v-else-if="batch?.state==='Idle'">选择 80 题模拟演练，或使用本机工具链运行 8 个内置样例。两种模式均不读取学生答卷，不修改成绩。</p>
 <p v-else>40 份模拟答卷 · 每份 2 题 · 五种语言逐题处理。仅模拟判题结果，不读取学生答卷，不写入成绩。</p>
 <p v-if="error||batch?.error" role="alert" class="warn">{{error||batch?.error}}</p>
 <template v-if="batch && !batch.invalid">
 <section>
  <template v-if="batch.state!=='Idle'">
  <div class="bar"><strong>{{states[batch.state]}}</strong><b>{{batch.done}} / {{batch.total}} 题</b></div>
  <progress :value="batch.done" :max="batch.total" aria-label="演练进度"/>
  <div class="bar"><span>已用 {{duration(batch.elapsed)}}　·　待重试 {{batch.state==='Retry'?1:0}} 题</span>
   <span>{{batch.state==='Done'?'本批已保存':batch.eta===null?'完成 3 题后估算剩余时间':'预计还需 '+duration(batch.eta)}}</span></div>
  <p v-if="batch.state==='Stopping'">正在等待进程退出并回收临时文件，请勿关闭程序。</p>
  <p v-else-if="active && batch.done<batch.total">{{subject(batch.done)}}　{{lang(batch.done)}}　·　{{batch.real?batch.phase:last?.end===null?'模拟运行':'准备中'}}</p>
  <p v-else-if="batch.state==='Retry'" role="status">{{subject(batch.done)}} · {{last?.result}}，已停止后续任务。重试将从本题继续，保留故障记录。</p>
  <p v-else-if="batch.state==='Done'">本批演练已完成。再次开始时会归档本批记录。</p>
  <p v-else>每题完成后自动保存。离开此页面仍会运行，程序重启后可从未完成题继续。</p>
  <p v-if="batch.real && batch.state==='Done'">8 个样例均符合预期，其中 3 个故意触发异常。点击结果可查看执行记录。</p>
  <p v-if="batch.state==='Retry'&&last?.evidence?.error" class="warn">{{last.evidence.error}}</p>
  </template>
  <h2 v-else>选择批次</h2>
  <details v-if="batch.manifest && batch.version" class="versions">
   <summary>批次版本 · {{batch.version.slice(0,12)}}　查看工具链与任务</summary>
   <p>开始和续判时核对全部工具链，每项执行前后复核对应语言。下列编号为本批保存的 SHA-256 摘要前缀。工具未提供 Windows 文件版本时只显示文件名。</p>
   <div class="ids">电脑与系统 <code>{{batch.manifest.host.slice(0,12)}}</code>　执行引擎 <code>{{batch.manifest.engine.slice(0,12)}}</code></div>
   <div class="scroll">
    <table><thead><tr><th>语言</th><th>工具文件及文件版本</th><th>文件数</th><th>环境摘要</th></tr></thead>
     <tbody><tr v-for="(tool,name) in batch.manifest.tools" :key="name"><td>{{name}}</td><td>{{tool.names.join(' / ')}}</td><td>{{tool.files}}</td><td><code :title="tool.hash">{{tool.hash.slice(0,12)}}</code></td></tr></tbody>
    </table>
   </div>
   <details><summary>查看 8 个样例的源码与用例摘要</summary>
    <div v-for="(task,i) in batch.manifest.tasks" :key="i" class="task">{{i+1}}. {{task.language}} · {{subject(i)}}　源码 <code :title="task.source">{{task.source.slice(0,12)}}</code>　用例 <code :title="task.cases">{{task.cases.slice(0,12)}}</code></div>
   </details>
  </details>
  <p v-else-if="batch.real && batch.done>0" class="warn">旧批次未保存版本，已完成记录可查。继续实测请归档后新开一批。</p>
  <div class="actions">
   <button v-if="['Idle','Done'].includes(batch.state)" :disabled="busy" @click="act('start')">{{batch.state==='Idle'?'开始演练':'新一轮模拟演练'}}</button>
   <button v-if="['Idle','Done'].includes(batch.state)" :disabled="busy" @click="act('fixtures')">运行内置样例</button>
   <button v-if="batch.state==='Running'"  :disabled="busy" @click="act('pause')">暂停</button>
   <button v-if="['Stopped','Paused'].includes(batch.state)" :disabled="busy" @click="act('resume')">继续</button>
   <button v-if="batch.state==='Retry'" :disabled="busy" @click="act('retry')">重试并继续</button>
   <button v-if="['Stopped','Retry'].includes(batch.state)" class="alt" :disabled="busy" @click="act('archive')">归档并结束</button>
   <button v-if="(active&&batch.state!=='Stopping')||batch.state==='Paused'"  class="alt" :disabled="busy" @click="act('stop')">停止</button>
   <details v-if="!batch.real&&batch.state==='Running'"><summary>模拟故障</summary>
    <button class="alt" :disabled="busy" @click="act('disk')">模拟磁盘告警</button>
    <button class="alt" :disabled="busy" @click="act('cleanup')">模拟清理失败</button>
   </details>
  </div>
  <p v-if="['Idle','Done'].includes(batch.state)">模拟演练无需编译器。内置实测需 Python、JDK、C/C++ 编译工具及 solc，执行时独占自检引擎。</p>
 </section>
 <Grading v-if="batch.real&&batch.state==='Done'&&batch.version" :key="batch.id" :id="batch.id" :csrf="csrf" />
 <section>
  <div class="bar"><h2>运行记录</h2><label><input type="checkbox" v-model="failedOnly"> 仅看异常和未通过</label></div>
  <p v-if="!rows.length">{{failedOnly?'暂无异常或未通过记录':'开始后将逐题显示处理结果。'}}</p>
  <div v-else class="scroll"><table><thead><tr><th>{{batch.real?'内置样例':'模拟任务'}}</th><th>语言</th><th>开始时间</th><th>耗时</th><th>结果</th></tr></thead>
  <tbody><tr v-for="(a,n) in rows" :key="a.start+'-'+n"><td>{{subject(a.index)}}</td><td>{{lang(a.index)}}</td><td>{{new Date(a.start).toLocaleTimeString('zh-CN',{hour12:false})}}</td><td>{{a.end===null||a.result==='进程中断'?'—':(a.end-a.start)+' ms'}}</td><td :class="{warn:a.result&&!['通过','编译通过'].includes(a.result)}">
  <details v-if="a.evidence"><summary>{{a.result}} · 详情</summary>
   <div v-if="a.evidence.error">{{a.evidence.error}}</div>
   <template v-else>
    <div v-if="a.evidence.version">批次版本 {{a.evidence.version.slice(0,12)}}</div>
    <div v-if="a.evidence.build">编译 {{a.evidence.build.ms}} ms · 退出码 {{a.evidence.build.exit}}</div>
    <div v-if="a.evidence.link">链接 {{a.evidence.link.ms}} ms</div>
    <div v-for="(c,k) in a.evidence.cases" :key="k">用例 {{k+1}} · {{c.status}} · {{c.phase.ms}} ms · {{c.phase.processes}} 个进程<br>预期 {{c.expected}}，实际 {{c.actual.trim()||'空输出'}}</div>
   </template>
  </details>
  <template v-else>{{a.result||(batch.real?batch.phase:'模拟运行')}}</template></td></tr></tbody></table></div>
 </section>
 </template>
</div>
</template>
<style scoped>
.versions{margin:16px 0;color:#365361}.versions summary{cursor:pointer;color:#116656;font-weight:600}.versions[open]{padding:16px;background:#f5f9fa;border-radius:10px}.versions code{font-size:13px}.versions details{margin-top:16px}.versions .scroll{max-height:none}.task{margin:10px 0}
.batch>p,.batch section>p{color:#526677;line-height:1.7}.batch .warn{color:#a7411a}
.bar,.actions{display:flex;align-items:center;gap:12px;flex-wrap:wrap}.bar{justify-content:space-between}
.bar strong{color:#116656;font-size:20px}.bar b{font-size:24px}.bar h2{margin:0}.bar input{width:auto}
progress{width:100%;height:16px;accent-color:#148776;margin:14px 0}
.actions details{margin-left:auto}.actions summary{cursor:pointer;color:#486278}.actions button{margin:0 8px 0 0}
.scroll details{max-width:320px;overflow-wrap:anywhere}.scroll summary{cursor:pointer}.scroll details div{margin-top:6px;color:#42596b}.scroll{overflow:auto;max-height:460px;margin-top:16px}.scroll table{min-width:600px;width:100%}.scroll th{position:sticky;top:0;background:#edf4f6}
</style>

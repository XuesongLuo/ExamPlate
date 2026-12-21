<script setup lang="ts">
import {computed,ref,onMounted} from 'vue'
import BatchQueue from './BatchQueue.vue'
import Judge from './Judge.vue'
import Review from './Review.vue'
import Backup from './Backup.vue'
import {api} from './api'
const props=defineProps<{csrf:string}>()
type Row={key:string,title:string,id:number,ended:number,papers:number,questions:number,total:number,done:number,check:number,draft:number,broken?:boolean}
type Preview=Row&{existing:boolean,token:string,manifest:{exam:{roster:number,case_versions:number},snapshot:{sha256:string,created:number}}}
type Tool={name:string,command:string,result:{state:string,path?:string,version?:string}}
const rows=ref<Row[]>([]),current=ref<Row>(),preview=ref<Preview>(),tools=ref<Tool[]>([])
const busy=ref(''),error=ref(''),search=ref(''),filter=ref(''),page=ref('考试档案'),free=ref<number|null>(null)
const picker=ref<HTMLInputElement>(),review=ref<InstanceType<typeof Review>>(),dialog=ref<HTMLDialogElement>()
const prefix=computed(()=>'/w/'+current.value?.key)
const visible=computed(()=>rows.value.filter(r=>(r.title+' '+r.key).toLowerCase().includes(search.value.trim().toLowerCase())&&(!filter.value||(!r.broken&&(filter.value==='复核'?r.check:filter.value==='完成'?r.done===r.total:r.done<r.total)))))
const valid=computed(()=>rows.value.filter(r=>!r.broken))
const sum=(key:'papers'|'check'|'done'|'total')=>valid.value.reduce((n,r)=>n+r[key],0)
const date=(s:number)=>new Date(s*1000).toLocaleString('zh-CN',{hour12:false})
async function run(label:string,fn:()=>Promise<void>){
 if(busy.value)return
 error.value='';busy.value=label
 try{await fn()}catch(e){error.value=e instanceof Error?e.message:String(e)}finally{busy.value=''}
}
async function load(){
 const data=await api('/studio/list')
 rows.value=data.rows.sort((a:Row,b:Row)=>(b.ended||0)-(a.ended||0))
 free.value=data.free
}
const refresh=()=>run('正在读取档案',load)
function navigate(next:string){
 if(busy.value)return
 const go=()=>{
  page.value=next;error.value=''
  if(next==='考试档案'){current.value=undefined;void refresh()}
  window.scrollTo(0,0)
 }
 if(review.value)review.value.guard(go)
 else go()
}
function open(r:Row){current.value=r;navigate('阅卷')}
function choose(file?:File){
 if(picker.value)picker.value.value=''
 if(!file)return
 void run('正在校验考试包与逐题答案',async()=>{
  if(!/\.examzip$/i.test(file.name))throw Error('请选择 ExamPlate 导出的 .examzip 文件。')
  if(file.size>1024**3+131072)throw Error('考试包超过大小限制。')
  const result=await fetch('/studio/preview',{method:'POST',body:file,headers:{'X-CSRF-Token':props.csrf}})
  const data=await result.json()
  if(!result.ok)throw Error(data.message)
  preview.value=data
  dialog.value?.showModal()
 })
}
function finish(confirm:boolean){
 if(!preview.value||busy.value)return
 const token=preview.value.token
 dialog.value?.close();preview.value=undefined
 void run(confirm?'正在打开工作库':'正在取消',async()=>{
  const r=await api('/studio/'+(confirm?'confirm/':'cancel/')+token,'POST',{},props.csrf,undefined,120000)
  if(!confirm)return
  await load()
  const found=rows.value.find(x=>x.key===r.key)
  if(!found||found.broken)throw Error('工作库无法读取，请核对档案。')
  current.value=found;page.value='阅卷';window.scrollTo(0,0)
 })
}
type Capture={peak_disk_bytes:number,disk_samples:number,isolated:boolean,memory_mib:number,processes:number,status:string,elapsed_ms:number,exit:number|null,stdout:string,stderr:string,stdout_bytes:number,stderr_bytes:number,peak_bytes:number|null,truncated:boolean}
type Probe={checks?:{name:string,ok:boolean,delay?:number|null,extra?:number|null,blocked?:boolean}[],elapsed?:number,processes?:number,passed:boolean,status:string,build?:Capture,link?:Capture|null,cases:{name:string,status:string,expected:string,ok:boolean,out:Capture}[]}
const probes:Record<string,string>={isolation:'联合隔离',disk:'磁盘保护',python:'Python',java:'Java',c:'C',cpp:'C++',solidity:'Solidity 编译',chain:'合约部署与回滚',limits:'异常与限额'}
const results=ref<Record<string,Probe>>({})
const selected=ref('')
const result=computed(()=>results.value[selected.value])
const phases=computed(()=>{
 const r=result.value
 if(!r)return []
 const rows=r.cases.map(c=>({name:c.name,status:c.status,ok:c.ok,out:c.out,expected:c.expected}))
 if(r.link)rows.unshift({name:'链接',status:r.link.status,ok:r.link.status==='正常退出',out:r.link,expected:'正常退出'})
 if(r.build)rows.unshift({name:'编译',status:r.build.status,ok:r.build.status==='正常退出',out:r.build,expected:'正常退出'})
 return rows
})
function probe(lang:string){
 selected.value=lang
 delete results.value[lang]
 void run('正在运行 '+probes[lang]+' 内置样例',async()=>{
  results.value[lang]=await api('/studio/selftest/'+lang,'POST',{},props.csrf,undefined,60000)
 })
}
const portable=ref(false)
function scan(){void run('正在读取工具版本',async()=>{
 const result=await api('/studio/tools','POST',{},props.csrf,undefined,60000)
 tools.value=result.tools
 portable.value=result.portable
})}
onMounted(()=>{document.title='ExamJudge · 阅卷中心';void refresh()})
</script>
<template>
<header class="studio">
 <strong><span>✓</span> ExamJudge</strong>
 <nav><button v-for="name in current?['考试档案','阅卷','判题','备份','批量演练','环境检查']:['考试档案','批量演练','环境检查']" :key="name" :aria-current="page===name?'page':undefined" :disabled="!!busy" @click="navigate(name)">{{name}}</button></nav>
 <small>●　离线阅卷 · 仅本机</small>
</header>
<main class="desk">
 <p v-if="error" role="alert" class="warn">{{error}}</p>
 <p v-if="busy" role="status">{{busy}}…</p>
 <template v-if="page==='考试档案'">
  <div class="line"><h1>考试档案</h1><button class="alt" :disabled="!!busy" @click="refresh">刷新进度</button></div>
  <section class="overview">
   <div><span>已收答卷</span><strong>{{sum('papers')}} 份</strong></div>
   <div><span>已确认评分项</span><strong>{{sum('done')}} / {{sum('total')}}</strong></div>
   <div><span>需复核</span><strong>{{sum('check')}} 项</strong></div>
   <div class="drop" @dragover.prevent @drop.prevent="choose($event.dataTransfer?.files[0])">
    <input hidden type="file" accept=".examzip" ref="picker" aria-label="考试包文件" @change="choose(($event.target as HTMLInputElement).files?.[0])">
    <button :disabled="!!busy" @click="picker?.click()">＋ 选择考试包</button><span>或拖入 .examzip 预览</span>
   </div>
  </section>
  <div class="line filters"><h2>本机档案 · {{visible.length}}</h2>
   <input v-model="search" type="search" aria-label="查找考试档案" placeholder="搜索考试名称或档案编号">
   <select aria-label="档案进度" v-model="filter"><option value="">全部进度</option><option value="待阅">尚未完成</option><option value="复核">需复核</option><option value="完成">已完成</option></select>
  </div>
  <section class="empty" v-if="!visible.length&&!busy">
   <h2>{{rows.length?'没有匹配的考试':'导入第一场考试'}}</h2>
   <p>{{rows.length?'请修改关键词或进度筛选。':'在机房教师端完成收卷后，选择「收卷与导出 → 导出 ExamJudge 考试包」。'}}</p>
   <span v-if="!rows.length">只打开可信教师机导出的文件。普通答卷 ZIP 不能用于改分。</span>
  </section>
  <section class="record" v-for="r in visible" :key="r.key">
   <div><h2>{{r.title}}</h2><span v-if="!r.broken">{{date(r.ended)}} 截止 · {{r.papers}} 份 · {{r.questions}} 题</span><details><summary>档案 {{r.key.slice(0,12)}}</summary><code>{{r.key}}</code></details></div>
   <template v-if="!r.broken">
    <div><b>已确认 {{r.done}} / {{r.total}}</b><progress :max="r.total" :value="r.done"></progress><span>草稿 {{r.draft}}　需复核 {{r.check}}</span></div>
    <button :disabled="!!busy" @click="open(r)">{{r.done===r.total?'查看成绩':'继续阅卷'}}</button>
   </template>
  </section>
  <small>按本机档案分别统计，同一场考试的不同副本会分别计入。<template v-if="free!=null">　可用空间 {{(free/1024**3).toFixed(1)}} GB</template></small>
 </template>
 <BatchQueue v-if="page==='批量演练'" :csrf="csrf"/>
 <template v-if="page==='环境检查'">
  <div class="line"><h1>环境检查</h1><button @click="scan" :disabled="!!busy">{{tools.length?'重新检测':'检测工具版本'}}</button></div>
  <section class="engine">
   <h2>执行引擎自检</h2>
   <p>仅运行内置样例。每次编译和运行都使用 AppContainer 与 Job Object，隔离失败即停止。不会执行学生代码或修改成绩。</p>
   <nav aria-label="选择自检项目">
    <button v-for="(name,id) in probes" :key="id" :class="{alt:selected!==id}" :disabled="!!busy" @click="probe(String(id))">{{name}}{{results[id]?(results[id].passed?' ✓':' !'):''}}</button>
   </nav>
   <small v-if="!selected">普通语言测试编译和两组输入，合约部署与回滚测试使用临时内存链，验证单合约、五文件项目和权限反例，完成后自动销毁。磁盘保护及异常与限额测试需要 Python。</small>
   <template v-if="result">
    <b :class="{warn:!result.passed}" role="status">{{probes[selected]}} · {{result.status}}</b>
    <p v-if="selected==='limits'">下表包含故意触发的异常。符合预期即表示自检通过。超时只代表程序未在规定时间内结束。Windows 报告的作业峰值可能高于限额，内存测试以相同申请在两档限额下的实际结果为准。</p>
    <div v-if="result.checks">
     <p>{{result.processes}} 个进程 · {{result.elapsed}} ms · 已清理临时配置和工作目录</p>
     <div class="checks"><div v-for="check in result.checks" :key="check.name" :class="{warn:!check.ok}">{{check.ok?'✓':'未通过'}}　{{check.name}}<template v-if="selected==='disk'"><br>{{check.blocked?'已阻止启动':'已终止进程树'}}<span v-if="check.delay!=null"> · 检测延迟 {{check.delay}} ms</span><span v-if="check.extra!=null"> · 超出 {{check.extra}} 字节</span></template></div></div>
     <p v-if="selected==='disk'">用内置 Python 样例写入 8 KiB，测试 4 KiB 上限，并模拟空间不足与监控失效。语言自检每 50 毫秒检查一次，单阶段可写目录上限 256 MiB，预留 1 GiB。两次检查之间仍可能超量写入。</p>
     <p v-else>网络项检查本机临时端口和阅卷端口 8080，前后均有正常连接对照。超时表示测试期间未连通。外网和局域网仍待验证。请分别点击语言按钮检查本机工具链。</p>
    </div>
    <p v-if="phases.length && phases.every(row=>row.out.isolated)">已核验各阶段的容器身份与作业归属，临时目录已清理。</p>
    <table v-if="!result.checks"><thead><tr><th>阶段或样例</th><th>实际结果</th><th>耗时</th><th>作业峰值 / 限额</th><th>标准输出 / 错误</th></tr></thead>
     <tbody><tr v-for="row in phases" :key="row.name">
      <td>{{row.name}}</td><td :class="{warn:!row.ok}">{{row.ok?'✓':'!'}} {{row.status}}</td>
      <td>{{row.out.elapsed_ms}} ms</td><td>{{row.out.peak_bytes?(row.out.peak_bytes/1048576).toFixed(1)+' MiB':'不可用'}} / {{row.out.memory_mib}} MiB</td>
      <td><details><summary>{{row.out.stdout_bytes}} / {{row.out.stderr_bytes}} 字节{{row.out.truncated?' · 已截断':''}}</summary>
       <div>进程 {{row.out.processes}} 个，已清理 · 退出码 {{row.out.exit??'强制终止'}} · 预期 {{row.expected}}</div>
       <div>磁盘检查 {{row.out.disk_samples}} 次 · 可写目录采样峰值 {{row.out.peak_disk_bytes}} 字节</div>
       <pre>标准输出　{{row.out.stdout||'（空）'}}<br>标准错误　{{row.out.stderr||'（空）'}}</pre>
      </details></td>
     </tr></tbody>
    </table>
   </template>
  </section>
  <section><h2>本机工具版本</h2>
   <p v-if="!tools.length">离线版自动查找程序旁的 Toolchains 文件夹。点击检测可核对 Java、Python、C、C++ 、Solidity 和本地链运行时的完整性。</p>
   <p v-else-if="portable">正在使用便携工具链。请保留完整的 Toolchains 文件夹。某种语言检测失败时，其他语言和人工阅卷仍可用。</p>
   <p v-else>当前使用本机 PATH。请仅在可信的开发环境中检测。</p>
   <template v-if="tools.length">
   <table><thead><tr><th>工具</th><th>检测结果</th><th>版本与位置</th></tr></thead><tbody>
    <tr v-for="t in tools" :key="t.name"><td>{{t.name}}</td><td :class="{warn:t.result.state!=='已检测'}">{{t.result.state}}</td>
    <td>{{t.result.version||(portable?'请从原始压缩包重新完整解压':'请检查 '+t.command+' 是否在 PATH 中')}}<div class="path">{{t.result.path}}</div></td></tr>
   </tbody></table>
   </template>
  </section>
 </template>
 <template v-if="current&&['备份','阅卷','判题'].includes(page)">
  <b>{{current.title}}　·　档案 {{current.key.slice(0,12)}}</b>
  <Review v-if="page==='阅卷'" ref="review" :prefix="prefix" :csrf="csrf" portable/>
  <Judge v-else-if="page==='判题'" :prefix="prefix" :csrf="csrf" portable/>
  <Backup v-else :prefix="prefix" :csrf="csrf" portable data="" page="备份"/>
 </template>
 <dialog ref="dialog" aria-label="考试包预览" @cancel.prevent="finish(false)">
  <template v-if="preview">
   <small>考试包预览　·　完整性校验通过</small><h2>{{preview.title}}</h2>
   <p>考试截止　{{date(preview.ended)}}<br>收卷 {{preview.papers}} 份 · 每份 {{preview.questions}} 题 · {{preview.manifest.exam.roster?'名单 '+preview.manifest.exam.roster+' 人':'自由登记'}} · 用例版本 {{preview.manifest.exam.case_versions}} 个</p>
   <p>打包时间　{{date(preview.manifest.snapshot.created)}}<br>档案编号　{{preview.manifest.snapshot.sha256.slice(0,12)}}</p>
   <p>包内已确认 {{preview.done}} / {{preview.total}} 项　草稿 {{preview.draft}}　需复核 {{preview.check}}</p>
   <p>{{preview.existing?'本机已有此档案，将继续使用已有评分。':'确认后在本机建立独立工作库，原始文件保持不变。'}}</p>
   <div class="line"><button class="alt" @click="finish(false)">取消</button><button @click="finish(true)">{{preview.existing?'打开已有档案':'确认导入'}}</button></div>
  </template>
 </dialog>
</main>
</template>
<style scoped>
.checks{display:grid;grid-template-columns:repeat(auto-fit,minmax(245px,1fr));gap:8px;color:#12574b}.checks div{background:#f0f6f6;border-radius:8px;padding:10px 14px}.engine{margin-top:18px}.engine nav{gap:8px}.engine pre{max-height:180px;max-width:420px;overflow:auto;font-size:13px}.engine table{min-width:680px}.engine td{vertical-align:top}
.studio{background:#132f43;color:white;padding:10px 5%;gap:36px;justify-content:flex-start}
.studio strong{letter-spacing:.4px}.studio strong span{background:#15816d;padding:4px 8px;border-radius:9px}
.studio nav,.studio button,.desk button{margin:0}.studio button{background:transparent;color:#cbdce5;padding:8px 16px}
.studio button[aria-current],.studio button:hover{background:#176958;color:white}.studio small{margin-left:auto;color:#a2dfcd}
.desk{width:min(1120px,92%);margin:32px auto}.desk h1{margin:0;font-size:30px}.desk h2{font-size:20px;overflow-wrap:anywhere}
.overview,.record{display:grid;align-items:center;gap:24px;margin-top:20px;grid-template-columns:1fr 1.2fr 1fr 1.5fr}
.overview strong,.desk span,.record progress{display:block}.overview strong{font-size:28px}.desk span,.path,.desk details{font-size:14px;color:#516878}
.drop{border:1px dashed #61a398;background:#f1f9f7;padding:14px 8px;text-align:center;border-radius:12px}.drop span{margin-top:5px}.drop input{display:none}
.filters{margin:28px 0 12px}.filters input{width:min(300px,100%);margin-left:auto}.filters select{width:auto}
.record{grid-template-columns:minmax(0,1.5fr) minmax(0,1fr) auto;margin:10px 0}.record progress{accent-color:#147360;width:100%;margin:6px 0}
.record summary{cursor:pointer}.desk code,.path{overflow-wrap:anywhere}.empty{text-align:center;padding:50px 16px}.desk dialog{border:0;border-radius:18px;color:inherit;padding:28px;width:min(490px,94vw)}.desk dialog::backdrop{background:#0a253a88}
@media(max-width:780px){.overview,.record{grid-template-columns:1fr 1fr}.studio{gap:10px}.studio small{display:none}.filters input{margin-left:0}}
</style>

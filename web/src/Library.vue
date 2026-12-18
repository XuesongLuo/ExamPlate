<script setup lang="ts">
import {computed,ref,onMounted,watch} from 'vue'
import CodeSetup from './CodeSetup.vue'
import CodeAnswer from './CodeAnswer.vue'
import {blankCode,initial,type Code} from './coding'
const advanced=ref(false),config=ref<Code>(blankCode())
import {api} from './api'
const props=defineProps<{page:string,csrf:string}>()
const emit=defineEmits<{go:[page:string]}>()
type Question={coding?:Code,code:string,course:string,kind:string,prompt:string,options:string[],answer:string,points:number,analysis:string}
type Entry={q:Question,enabled:boolean}
type Summary={id:number,title:string,total_cents:number}
type Exam={id:number,title:string,classes:string,status:string,minutes:number,ends_at:number|null,roster_id:number|null,paper_id:number}
type Preview={columns:string[],rows:{line:number,cells:string[]}[],errors:string[]}
const library=ref<{bank:Entry[],papers:Summary[],lists:{id:number,name:string}[],exams:Exam[]}>({bank:[],papers:[],lists:[],exams:[]})
const types=['单选','多选','判断','填空','简答','编程']
const filter=ref(''),kind=ref(''),busy=ref(false),message=ref(''),failure=ref('')
const selected=ref<(Question&{score:string})[]>([]),title=ref(''),show=ref(false)
const total=computed(()=>selected.value.reduce((sum,q)=>sum+amount(q.score),0))
const visible=computed(()=>library.value.bank.filter(({q})=>(!kind.value||q.kind===kind.value)&&[q.course,q.code,q.prompt].some(x=>x.includes(filter.value.trim()))))
const edit=ref(false),updating=ref(false)
const blank=()=>['','','单选','','','','','','','2','']
const cells=ref(blank())
const mode=ref('questions'),preview=ref<Preview>(),file=ref<File>(),limit=ref(30)
const plan=ref({paper_id:0,title:'',classes:'',minutes:60,roster_id:null as number|null})
const statuses:Record<string,string>={draft:'草稿',scheduled:'待开考',running:'进行中',ended:'已截止'}
function amount(s:string){
 return /^\d+(\.\d{1,2})?$/.test(s)&&Number(s)>0&&Number(s)<=1000000?Math.round(Number(s)*100):NaN
}
async function run(work:()=>Promise<void>){
 if(busy.value)return
 busy.value=true
 failure.value=message.value=''
 try{await work()}catch(e){failure.value=e instanceof Error?e.message:'请求失败，请重试'}
 finally{busy.value=false}
}
async function load(){library.value=await api('/admin/api/library')}
function post(path:string,body:unknown){return api('/admin/api/'+path,'POST',body,props.csrf)}
function row(q:Question){return [q.code,q.course,q.kind,q.prompt,...q.options,q.answer,String(q.points/100),q.analysis]}
function open(q?:Question){
 cells.value=q?row(q):blank()
 advanced.value=!!q?.coding
 config.value=q?.coding?JSON.parse(JSON.stringify(q.coding)):blankCode()
 edit.value=true
 updating.value=!!q
 message.value=failure.value=''
}
function saveQuestion(entry?:Entry){
 run(async()=>{
  const data=entry?row(entry.q):[...cells.value]
  if(!['单选','多选'].includes(data[2]))data.fill('',4,8)
  const coding=entry?entry.q.coding:advanced.value&&data[2]==='编程'?config.value:null
  const payload=coding?{...coding,files:coding.files.map(({file_id,...f})=>f)}:null
  await post('questions',{coding:payload,cells:data,update:!!entry||updating.value,enabled:entry?!entry.enabled:true})
  edit.value=false
  selected.value=selected.value.filter(q=>q.code!==data[0])
  await load()
  message.value='题库已更新，修改过的题目请重新选入试卷。'
 })
}
function clearImport(){preview.value=undefined;file.value=undefined;limit.value=30}
function choose(e:Event){
 const input=e.target as HTMLInputElement
 clearImport()
 file.value=input.files?.[0]
 input.value=''
 if(file.value)upload(false)
}
function upload(confirm:boolean){
 run(async()=>{
  if(!file.value||file.value.size>5*1024*1024)throw Error('请选择不超过 5 MB 的 XLSX 文件')
  const r=await fetch('/admin/api/imports/'+(confirm?'confirm':'preview')+'/'+mode.value,{
   method:'POST',headers:{'X-CSRF-Token':props.csrf},body:file.value})
  const data=await r.json()
  if(!r.ok)throw Error(data.message)
  if(!confirm){preview.value=data;return}
  clearImport()
  await load()
  message.value='已导入 '+data.count+' 条记录。'+(mode.value==='roster'?'创建考试时可选择这份名单。':'请前往组卷选题。')
 })
}
function previewCode(c:Code){
 return {...c,files:c.files.map((f,i)=>({...f,file_id:'f'+(i+1)})),dimensions:c.rubric.filter(r=>r.public)}
}
function add(q:Question){
 selected.value.push({...q,score:String(q.points/100)})
}
function move(i:number,d:number){
 const list=selected.value
 list.splice(i+d,0,...list.splice(i,1))
}
function savePaper(){
 run(async()=>{
  if(!total.value||!title.value.trim())throw Error('请检查标题、选题和分值')
  const items=selected.value.map(({score,...q})=>({...q,points:amount(score)}))
  const data=await post('papers',{title:title.value.trim(),items})
  plan.value.paper_id=data.id
  plan.value.title=title.value.trim()
  title.value=''
  selected.value=[]
  show.value=false
  await load()
  emit('go','考试')
 })
}
function create(){
 run(async()=>{
  await post('exams',{...plan.value,title:plan.value.title.trim(),classes:plan.value.classes.split(/[,，、\n]/).map(x=>x.trim()).filter(Boolean)})
  await load()
  message.value='已创建考试草稿，请核对后发布。'
 })
}
function advance(e:Exam){
 const start=e.status==='scheduled'
 if(!confirm(start?'现在开考并开始倒计时？':'确认发布并冻结试卷？'))return
 run(async()=>{await post('exams/'+e.id+(start?'/start':'/publish'),{});await load()})
}
watch(()=>props.page,()=>{message.value=failure.value='';show.value=false})
onMounted(()=>run(load))
</script>
<template>
 <div class="line"><h1>{{page}}</h1><button class="alt" :disabled="busy" @click="run(load)">刷新数据</button></div>
 <p v-if="failure" class="warn" role="alert">{{failure}}</p>
 <p v-if="message"><b>{{message}}</b></p>
 <section v-if="page==='导入'">
  <h2>从 Excel 批量导入</h2>
  <nav>
   <select aria-label="模板类型" v-model="mode" @change="clearImport" :disabled="busy"><option value="questions">试题</option><option value="roster">学生名单</option></select>
   <a :href="'/admin/api/templates/'+mode">下载空白模板</a>
  </nav>
  <p>试题可附带「评分项」和「项目文件」工作表。每表最多 2,000 条、5 MB。{{mode==='roster'?'学号请按文本填写，保留开头的零。':'题型可填单选、多选、判断、填空、简答、编程。选择题填四个选项，答案如 A 或 A,C。判断题填对或错。'}}</p>
  <label>选择 XLSX 文件预览<input type="file" accept=".xlsx" :disabled="busy" @change="choose"></label>
  <template v-if="preview">
   <b>{{file?.name}} · {{preview.rows.length}} 行</b>
   <div v-if="preview.errors.length" class="warn"><p>请在原文件修正后重新选择，当前未写入。</p><div v-for="e in preview.errors" :key="e">{{e}}</div></div>
   <button :disabled="busy||!!preview.errors.length" @click="upload(true)">确认导入</button>
   <div class="scroll"><table><thead><tr><th>行</th><th v-for="c in preview.columns" :key="c">{{c}}</th></tr></thead>
   <tbody><tr v-for="r in preview.rows.slice(0,limit)" :key="r.line"><td>{{r.line}}</td><td v-for="(v,i) in r.cells" :key="i">{{v}}</td></tr></tbody></table></div>
   <button v-if="limit<preview.rows.length" @click="limit+=50">查看更多</button>
  </template>
 </section>
 <template v-if="page==='题库'">
  <section v-if="edit">
   <h2>{{updating?'编辑题目':'手工录题'}}</h2>
   <div class="fields">
    <label>题号<input v-model.trim="cells[0]" :disabled="updating" maxlength="64"></label>
    <label>课程<input v-model.trim="cells[1]" maxlength="64"></label>
    <label>题型<select v-model="cells[2]"><option v-for="t in types" :key="t">{{t}}</option></select></label>
    <label>分值<input v-model.trim="cells[9]" inputmode="decimal"></label>
   </div>
   <label>题干<textarea v-model="cells[3]" rows="3"></textarea></label>
   <div v-if="['单选','多选'].includes(cells[2])" class="fields">
    <label v-for="(s,i) in ['A','B','C','D']" :key="s">选项{{s}}<input v-model.trim="cells[4+i]"></label>
   </div>
   <template v-if="cells[2]==='编程'">
    <label><input type="checkbox" v-model="advanced">使用代码模板、离线编辑器和分项评分</label>
    <CodeSetup v-if="advanced" v-model="config"/>
   </template>
   <label>参考答案<textarea v-model="cells[8]" rows="2" placeholder="单选如 A，多选如 A,C，判断填对或错"></textarea></label>
   <label>解析<textarea v-model="cells[10]" rows="2"></textarea></label>
   <nav><button :disabled="busy" @click="saveQuestion()">保存题目</button><button class="alt" @click="edit=false">取消</button></nav>
  </section>
  <nav v-else><button @click="open()">手工录题</button><button class="alt" @click="emit('go','导入')">批量导入</button></nav>
 </template>

 <section v-if="page==='组卷'">
  <div class="line"><h2>已选 {{selected.length}} 题</h2><b>总分 {{total>=0?total/100:'请检查分值'}}</b></div>
  <label>试卷标题<input v-model="title" maxlength="64"></label>
  <div v-for="(q,i) in selected" :key="q.code" class="selected">
   <div>{{i+1}}. {{q.kind}}　{{q.prompt}}</div>
   <div v-if="!show" class="line">
    <input class="score" aria-label="卷面分值" v-model.trim="q.score" inputmode="decimal">
    <button class="alt" :disabled="i===0" @click="move(i,-1)">上移</button>
    <button class="alt" :disabled="i===selected.length-1" @click="move(i,1)">下移</button>
    <button class="alt" @click="selected.splice(i,1)">移除</button>
   </div>
   <div v-else><b>{{q.score}} 分</b>
    <p v-if="q.kind==='判断'">对　/　错</p>
    <template v-else-if="['单选','多选'].includes(q.kind)"><p v-for="(v,j) in q.options" :key="j">{{'ABCD'[j]}}. {{v}}</p></template>
    <CodeAnswer v-else-if="q.coding" :config="previewCode(q.coding)" :value="initial(previewCode(q.coding))" :base="initial(previewCode(q.coding))" locked preview/>
    <textarea v-else readonly placeholder="在此作答"></textarea>
   </div>
  </div>
  <nav><button class="alt" :disabled="!selected.length" @click="show=!show">{{show?'返回调整':'学生视角预览'}}</button>
   <button :disabled="busy||!title.trim()||!total" @click="savePaper">保存试卷并创建场次</button></nav>
 </section>
 <section v-if="page==='题库'||(page==='组卷'&&!show)">
  <div class="fields"><label>搜索课程、题号或题干<input v-model="filter"></label>
   <label>筛选题型<select v-model="kind"><option value="">全部题型</option><option v-for="t in types" :key="t">{{t}}</option></select></label></div>
  <p v-if="!visible.length">没有匹配的题目。可在题库手工录题或批量导入。</p>
  <table v-else><thead><tr><th>题号 / 课程</th><th>题型</th><th>题干</th><th>分值</th><th>操作</th></tr></thead>
   <tbody><tr v-for="entry in visible" :key="entry.q.code">
    <td>{{entry.q.code}}<br>{{entry.q.course}}</td><td>{{entry.q.kind}}</td><td class="prompt">{{entry.q.prompt}}</td><td>{{entry.q.points/100}}</td>
    <td v-if="page==='题库'"><button class="alt" @click="open(entry.q)">编辑</button> <button class="alt" :disabled="busy" @click="saveQuestion(entry)">{{entry.enabled?'停用':'启用'}}</button></td>
    <td v-else><button :disabled="!entry.enabled||selected.some(q=>q.code===entry.q.code)" @click="add(entry.q)">{{!entry.enabled?'已停用':selected.some(q=>q.code===entry.q.code)?'已选':'选入'}}</button></td>
   </tr></tbody>
  </table>
 </section>
 <template v-if="page==='考试'">
  <section>
   <h2>创建场次</h2>
   <p v-if="!library.papers.length">请先在组卷页保存试卷。</p>
   <div class="fields">
    <label>试卷<select v-model="plan.paper_id"><option :value="0">请选择</option><option v-for="p in library.papers" :key="p.id" :value="p.id">#{{p.id}} {{p.title}} · {{p.total_cents/100}} 分</option></select></label>
    <label>考试名称<input v-model="plan.title" maxlength="64"></label>
    <label>时长（分钟）<input v-model.number="plan.minutes" type="number" min="1" max="720"></label>
    <label>允许班级<input v-model="plan.classes" placeholder="多个班级用逗号分隔"></label>
    <label>登记方式<select v-model="plan.roster_id"><option :value="null">自由登记</option><option v-for="l in library.lists" :key="l.id" :value="l.id">名单 #{{l.id}} {{l.name}}</option></select></label>
   </div>
   <button :disabled="busy||!plan.paper_id||!plan.title.trim()||!plan.classes.trim()" @click="create">创建草稿</button>
  </section>
  <section v-for="e in library.exams" :key="e.id">
   <div class="line"><h2>#{{e.id}} {{e.title}}</h2><b>{{statuses[e.status]}}</b></div>
   <p>试卷 #{{e.paper_id}}　{{e.minutes}} 分钟　{{JSON.parse(e.classes).join('、')}}　{{e.roster_id?'名单 #'+e.roster_id:'自由登记'}}</p>
   <p v-if="e.ends_at">截止时间　{{new Date(e.ends_at*1000).toLocaleString('zh-CN')}}</p>
   <button v-if="['draft','scheduled'].includes(e.status)" :disabled="busy" @click="advance(e)">{{e.status==='draft'?'发布试卷':'开始考试'}}</button>
  </section>
 </template>
</template>
<style scoped>
.fields { display:grid; grid-template-columns:repeat(auto-fit,minmax(175px,1fr)); gap:14px }
.selected { border-top:1px solid #dae3ea; padding:14px 0; white-space:pre-wrap; overflow-wrap:anywhere }
.score { width:95px }
.scroll { overflow:auto; max-height:440px }
th { white-space:nowrap }
td { overflow-wrap:anywhere; min-width:64px }
.prompt { width:40%; white-space:pre-wrap }
.scroll td { min-width:110px }
button:disabled { opacity:.45 }
</style>

<script setup lang="ts">
import {computed,ref,onMounted,watch} from 'vue'
import PaperDetails from './PaperDetails.vue'
import CodeSetup from './CodeSetup.vue'
import CodeAnswer from './CodeAnswer.vue'
import {blankCode,initial,type Code} from './coding'
const advanced=ref(false),config=ref<Code>(blankCode())
import {api} from './api'
const props=defineProps<{page:string,csrf:string}>()
const emit=defineEmits<{go:[page:string]}>()
type Question={coding?:Code,code:string,course:string,kind:string,prompt:string,options:string[],answer:string,points:number,analysis:string}
type Entry={q:Question,enabled:boolean,revision:number}
type Rule={kind:string,points:number,count:number}
type Summary={randomized:boolean,id:number,title:string,total_cents:number,count:number,uses:number}
type Exam={revision:number,configured:boolean,cancelled_at:number|null,id:number,title:string,classes:string,status:string,minutes:number,ends_at:number|null,roster_id:number|null,paper_id:number}
type Preview={columns:string[],rows:{line:number,cells:string[]}[],errors:string[]}
const library=ref<{bank:Entry[],papers:Summary[],lists:{id:number,name:string}[],exams:Exam[]}>({bank:[],papers:[],lists:[],exams:[]})
const types=['单选','多选','判断','填空','简答','编程']
const filter=ref(''),kind=ref(''),busy=ref(false),message=ref(''),failure=ref('')
const selected=ref<(Question&{score:string})[]>([]),title=ref(''),show=ref(false)
const randomized=ref(false),expanded=ref(false)
const quotas=ref<Record<string,number>>({})
const order=ref([...types])
const perType=ref<Record<string,string>>({})
const keyFor=(kind:string,points:number)=>kind==='编程'?kind+'-'+points:kind
type Picked=typeof selected.value[number]
function scoreOf(q:Picked){
 return randomized.value&&q.kind!=='编程'?(perType.value[q.kind]??q.score):q.score
}
function useRandom(){
 randomized.value=true
 show.value=false
 for(const q of selected.value)perType.value[q.kind]??=q.score
}
const sections=computed(()=>order.value.filter(t=>selected.value.some(q=>q.kind===t)))
const ordered=computed(()=>randomized.value?sections.value.flatMap(t=>selected.value.filter(q=>q.kind===t)):selected.value)
function shiftKind(list:string[],kind:string,d:number){
 const i=list.indexOf(kind)
 const j=i+d
 if(i>=0&&j>=0&&j<list.length)list.splice(j,0,...list.splice(i,1))
}
function moveKind(kind:string,d:number){
 const next=[...sections.value]
 shiftKind(next,kind,d)
 let index=0
 order.value=order.value.map(t=>next.includes(t)?next[index++]:t)
}
const groups=computed(()=>{
 const map=new Map<string,{key:string,kind:string,points:number,available:number}>()
 for(const q of ordered.value){
  const points=amount(scoreOf(q)),key=keyFor(q.kind,points)
  const group=map.get(key)??{key,kind:q.kind,points,available:0}
  group.available++
  map.set(key,group)
 }
 return [...map.values()]
})
const rules=computed(()=>groups.value.map(({key,kind,points})=>({kind,points,count:quotas.value[key]??1})))
const size=computed(()=>randomized.value?rules.value.reduce((sum,r)=>sum+Number(r.count),0):selected.value.length)
const valid=computed(()=>size.value>0&&size.value<=200&&(!randomized.value||rules.value.every((r,i)=>Number.isInteger(r.count)&&r.count>=0&&r.count<=groups.value[i].available&&(!r.count||r.points>0))))
const total=computed(()=>randomized.value?rules.value.reduce((sum,r)=>r.count?sum+r.points*r.count:sum,0):selected.value.reduce((sum,q)=>sum+amount(q.score),0))
function removeCandidate(q:Picked){
 selected.value.splice(selected.value.indexOf(q),1)
 if(!selected.value.some(x=>x.kind===q.kind))delete perType.value[q.kind]
 for(const key of Object.keys(quotas.value))if(!groups.value.some(g=>g.key===key))delete quotas.value[key]
}
function resetRules(){
 quotas.value={}
 perType.value={}
 order.value=[...types]
}
const draftOrder=ref<{exam:Exam,kinds:string[]}>()
function editOrder(exam:Exam){
 run(async()=>{
  const data=await api('/admin/api/papers/'+exam.paper_id)
  draftOrder.value={exam,kinds:[...new Set<string>(data.rules.map((r:Rule)=>r.kind))]}
 })
}
function saveOrder(){
 const current=draftOrder.value
 if(!current)return
 run(async()=>{
  await post('exams/'+current.exam.id+'/order',{revision:current.exam.revision,kinds:current.kinds})
  draftOrder.value=undefined
  await load()
  message.value='已保存本场题型顺序，原试卷及其他场次不变。'
 })
}
const course=ref(''),availability=ref(''),pageNo=ref(1)
const courses=computed(()=>[...new Set(library.value.bank.map(x=>x.q.course))].sort((a,b)=>a.localeCompare(b,'zh-CN')))
const contains=(text:string,term:string)=>text.toLowerCase().includes(term.trim().toLowerCase())
const visible=computed(()=>library.value.bank.filter(({q,enabled})=>
 (!kind.value||q.kind===kind.value)&&(!course.value||course.value===q.course)&&
 (!availability.value||enabled===(availability.value==='enabled'))&&
 [q.course,q.code,q.prompt].some(x=>contains(x,filter.value))))
const eligible=computed(()=>{
 const used=new Set(selected.value.map(q=>q.code))
 return visible.value.filter(e=>e.enabled&&!used.has(e.q.code))
})
function includeMatches(){for(const e of eligible.value)add(e.q)}
const pageCount=computed(()=>Math.max(1,Math.ceil(visible.value.length/25)))
const paged=computed(()=>visible.value.slice((pageNo.value-1)*25,pageNo.value*25))
watch([course,availability,filter,kind],()=>pageNo.value=1)
watch(pageCount,n=>pageNo.value=Math.min(n,pageNo.value))
function clearFilters(){filter.value=kind.value=course.value=availability.value='';pageNo.value=1}
const editingRevision=ref(0)
const paperSearch=ref(''),examSearch=ref(''),stage=ref('')
const papers=computed(()=>library.value.papers.filter(p=>contains('#'+p.id+' '+p.title,paperSearch.value)))
const exams=computed(()=>library.value.exams.filter(e=>
 (stage.value?e.status===stage.value:e.status!=='cancelled')&&contains('#'+e.id+' '+e.title+' '+e.classes+' '+paperName(e.paper_id),examSearch.value)))
const sourceId=ref<number>()
const detail=ref<{title:string,items:Question[],rules?:Rule[],paper?:Summary}>()
const editingPlan=ref<Exam>()
function paperName(id:number){return library.value.papers.find(p=>p.id===id)?.title??''}
function inspect(p:Summary){
 run(async()=>{
  const data=await api('/admin/api/papers/'+p.id)
  detail.value={title:'#'+p.id+' '+p.title,items:data.items,rules:data.rules,paper:p}
 })
}
function inspectById(id:number){
 const p=library.value.papers.find(p=>p.id===id)
 if(p)inspect(p)
}
function copyPaper(p:Summary,items?:Question[]){
 if((selected.value.length||title.value)&&!confirm('将替换组卷页尚未保存的内容，继续复制吗？'))return
 run(async()=>{
  const data=items?detail.value!:await api('/admin/api/papers/'+p.id)
  const frozen:Question[]=data.items
  expanded.value=false
  randomized.value=!!data.rules
  resetRules()
  const stored:Rule[]=data.rules??[]
  order.value=[...new Set([...stored.map(r=>r.kind),...types])]
  for(const r of stored){
   const key=keyFor(r.kind,r.points)
   quotas.value[key]=(quotas.value[key]??0)+r.count
   perType.value[r.kind]??=String(r.points/100)
  }
  selected.value=frozen.map(q=>({...q,score:String(q.points/100)}))
  sourceId.value=p.id
  title.value=p.title.slice(0,59)+'（副本）'
  detail.value=undefined
  clearFilters()
  emit('go','组卷')
  window.scrollTo(0,0)
 })
}
function resetPaper(){
 if(!confirm('清空当前组卷内容？已保存试卷不受影响。'))return
 selected.value=[];resetRules();randomized.value=false;expanded.value=false;title.value='';sourceId.value=undefined;show.value=false
}
const editingEnabled=ref(true)
const edit=ref(false),updating=ref(false)
const blank=()=>['','','单选','','','','','','','2','']
const cells=ref(blank())
const mode=ref('questions'),preview=ref<Preview>(),file=ref<File>(),limit=ref(30)
const emptyPlan=()=>({paper_id:0,title:'',classes:'',minutes:60,roster_id:null as number|null})
const plan=ref(emptyPlan())
function resetPlan(){
 editingPlan.value=undefined
 plan.value=emptyPlan()
}
function replacePlan(){
 return !(editingPlan.value||plan.value.title||plan.value.classes||plan.value.paper_id||plan.value.roster_id||plan.value.minutes!==60)
  ||confirm('将替换考试页未提交的表单，是否继续？')
}
function usePaper(p:Summary){
 if(!replacePlan())return
 resetPlan()
 plan.value.paper_id=p.id
 plan.value.title=p.title
 detail.value=undefined
 emit('go','考试')
 window.scrollTo(0,0)
}
function fillPlan(e:Exam,copy=false){
 if(!replacePlan())return
 editingPlan.value=copy?undefined:e
 plan.value={paper_id:e.paper_id,title:copy?e.title.slice(0,59)+'（副本）':e.title,
  classes:JSON.parse(e.classes).join('，'),minutes:e.minutes,roster_id:e.roster_id}
 failure.value=message.value=''
 window.scrollTo(0,0)
}
function togglePlan(e:Exam){
 const restore=e.status==='cancelled'
 if(!confirm((restore?'恢复草稿':'作废草稿')+' #'+e.id+' '+e.title+'？'+(restore?'恢复后需另行发布。':'作废后无法发布，可在已作废列表恢复。')))return
 run(async()=>{
  await post('exams/'+e.id+(restore?'/restore':'/cancel'),{revision:e.revision})
  if(editingPlan.value?.id===e.id)resetPlan()
  await load()
  message.value=restore?'已恢复为草稿。':'草稿已作废，可筛选「已作废」查看。'
  window.scrollTo(0,0)
 })
}
const statuses:Record<string,string>={cancelled:'已作废',draft:'草稿',scheduled:'待开考',running:'进行中',ended:'已截止'}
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
function open(q?:Question,enabled=true,revision=0,copy=false){
 editingRevision.value=revision
 window.scrollTo(0,0)
 editingEnabled.value=enabled
 cells.value=q?row(q):blank()
 advanced.value=!!q?.coding
 config.value=q?.coding?JSON.parse(JSON.stringify(q.coding)):blankCode()
 edit.value=true
 updating.value=!!q&&!copy
 if(copy){cells.value[0]='';editingEnabled.value=true}
 message.value=failure.value=''
}
function saveQuestion(entry?:Entry){
 run(async()=>{
  const data=entry?row(entry.q):[...cells.value]
  if(!['单选','多选'].includes(data[2]))data.fill('',4,8)
  const coding=entry?entry.q.coding:advanced.value&&data[2]==='编程'?config.value:null
  if(!entry&&coding?.language==='Solidity'&&!coding.contract_test?.source.trim())throw Error('请添加正式合约测试并填写教师测试代码。')
  const payload=coding?{...coding,files:coding.files.map(({file_id,...f})=>f)}:null
  await post('questions',{revision:entry?.revision??editingRevision.value,coding:payload,cells:data,update:!!entry||updating.value,enabled:entry?!entry.enabled:editingEnabled.value})
  edit.value=false
  if(!entry&&!updating.value)clearFilters()
  if(!sourceId.value)selected.value=selected.value.filter(q=>q.code!==data[0])
  await load()
  message.value='题库已更新。已保存的试卷及场次不受影响。'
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
function previewCode(c:Code,points:number){
 // Same cumulative rounding in cents as scale_rubric on the server.
 const sum=c.rubric.reduce((n,r)=>n+r.points,0)
 let weight=0,allocated=0
 const rubric=!sum||!Number.isInteger(points)||points<c.rubric.length?c.rubric:c.rubric.map((r,i)=>{
  weight+=r.points
  const share=Number((BigInt(weight)*BigInt(points)+BigInt(Math.floor(sum/2)))/BigInt(sum))
  const target=Math.max(allocated+1,Math.min(share,points-c.rubric.length+i+1))
  const scaled={...r,points:target-allocated}
  allocated=target
  return scaled
 })
 return {...c,rubric,files:c.files.map((f,i)=>({...f,file_id:'f'+(i+1)})),dimensions:rubric.filter(r=>r.public)}
}
function changeScore(q:Picked,value:string){
 const key=keyFor(q.kind,amount(q.score))
 const next=keyFor(q.kind,amount(value))
 const old=groups.value.find(g=>g.key===key)
 const dest=groups.value.find(g=>g.key===next)
 q.score=value
 if(!randomized.value||!old||key===next)return
 // A change of point band must not silently add a question to the exam.
 const count=quotas.value[key]??1
 const moved=count===old.available?1:0
 if(old.available===1)delete quotas.value[key]
 else quotas.value[key]=count-moved
 quotas.value[next]=(dest?(quotas.value[next]??1):0)+moved
}
function add(q:Question){
 if(randomized.value)perType.value[q.kind]??=String(q.points/100)
 selected.value.push({...q,score:String(q.points/100)})
}
function move(i:number,d:number){
 const list=selected.value
 list.splice(i+d,0,...list.splice(i,1))
}
function savePaper(createExam=true){
 if(createExam&&!replacePlan())return
 run(async()=>{
  if(!valid.value||!total.value||!title.value.trim())throw Error('请检查标题、选题和分值')
  const active=rules.value.filter(r=>r.count>0)
  const included=new Set(active.map(r=>keyFor(r.kind,r.points)))
  const items=ordered.value.filter(q=>!randomized.value||included.has(keyFor(q.kind,amount(scoreOf(q))))).map(item=>{
   const {score,...q}=item
   return {...q,points:amount(scoreOf(item))}
  })
  const data=await post('papers',{rules:randomized.value?active:undefined,source_id:sourceId.value,title:title.value.trim(),items})
  if(createExam){
   resetPlan()
   plan.value.paper_id=data.id
   plan.value.title=title.value.trim()
  }
  sourceId.value=undefined
  paperSearch.value=''
  title.value=''
  selected.value=[];resetRules();randomized.value=false;expanded.value=false
  show.value=false
  await load()
  emit('go',createExam?'考试':'试卷')
  window.scrollTo(0,0)
 })
}
function create(){
 run(async()=>{
  const current=editingPlan.value
  await post(current?'exams/'+current.id+'/edit':'exams',{...plan.value,revision:current?.revision,title:plan.value.title.trim(),classes:plan.value.classes.split(/[,，、\n]/).map(x=>x.trim()).filter(Boolean)})
  resetPlan()
  stage.value=examSearch.value=''
  await load()
  message.value=current?'已更新草稿 #'+current.id+'，请核对后发布。':'已创建考试草稿，请核对后发布。'
 })
}
function advance(e:Exam){
 const start=e.status==='scheduled'
 const summary=['#'+e.id+' '+e.title,'试卷 #'+e.paper_id+' '+paperName(e.paper_id),
  JSON.parse(e.classes).join('、')+' · '+e.minutes+' 分钟 · '+(e.roster_id?'名单 #'+e.roster_id:'自由登记')].join('\n')
 if(!confirm(summary+'\n'+(start?'现在开考并开始倒计时？':'确认发布并冻结试卷？发布后无法修改。')))return
 run(async()=>{await post('exams/'+e.id+(start?'/start':'/publish'),{revision:e.revision});await load()})
}
watch(()=>props.page,()=>{
 draftOrder.value=undefined
 message.value=failure.value=''
 show.value=false
 if(['考试','试卷'].includes(props.page))void run(load)
})
onMounted(()=>run(load))
</script>
<template>
 <PaperDetails v-if="detail" :title="detail.title" :items="detail.items" :rules="detail.rules" @close="detail=undefined">
  <template v-if="detail.paper">
   <button class="alt" @click="copyPaper(detail.paper,detail.items)">复制组卷</button>
   <button @click="usePaper(detail.paper)">用此卷创建场次</button>
  </template>
 </PaperDetails>
 <div class="line"><h1>{{page==='试卷'?'试卷管理':page}}</h1><button class="alt" :disabled="busy" @click="run(load)">刷新数据</button></div>
 <p v-if="failure" class="warn" role="alert">{{failure}}</p>
 <p v-if="message"><b>{{message}}</b></p>
 <section v-if="page==='导入'">
  <h2>从 Excel 批量导入</h2>
  <nav>
   <select aria-label="模板类型" v-model="mode" @change="clearImport" :disabled="busy"><option value="questions">试题</option><option value="roster">学生名单</option></select>
   <a :href="'/admin/api/templates/'+mode">下载空白模板</a>
   <template v-if="mode==='questions'">
    <a href="/admin/api/templates/programs">Python、Java、C、C++ 模板</a>
    <a href="/admin/api/templates/solidity">Solidity 合约模板</a>
   </template>
  </nav>
  <p v-if="mode==='questions'">启用学生自测时，普通编程题在「公开用例」填 3 组，在「测试用例」另填 8 组隐藏计分数据，输入不能重复。Solidity 仅用于正式合约判题，请在「合约测试」填写可信 JS/TS 脚本，断言组数量按评分项设置。自测须在监考页开启。</p>
  <p>Python、Java、C、C++ 请在「评分项」和「测试用例」表按题号和评分项编号填写。输入、预期输出支持单元格内换行，分值合计须等于对应评分项满分。Solidity 使用「合约测试」表，项目题可附「项目文件」。{{mode==='roster'?'学号请按文本填写，保留开头的零。':'题型可填单选、多选、判断、填空、简答、编程。选择题填四个选项，答案如 A 或 A,C。判断题填对或错。'}}</p>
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

 <section v-if="page==='试卷'">
  <div class="line"><strong>已保存试卷 · {{papers.length}} 份</strong><button @click="emit('go','组卷')">前往组卷</button></div>
  <label>查找试卷<input v-model="paperSearch" placeholder="输入试卷编号或标题"></label>
  <p v-if="!papers.length">没有匹配的试卷，请检查搜索条件或先组卷。</p>
  <table v-else>
   <thead><tr><th>试卷编号与标题</th><th>题量</th><th>总分</th><th>使用场次</th><th>操作</th></tr></thead>
   <tbody><tr v-for="p in papers" :key="p.id">
    <td>#{{p.id}}　{{p.title}} {{p.randomized?'· 随机卷':''}}</td><td>{{p.count}} 题</td><td>{{p.total_cents/100}} 分</td><td>{{p.uses}}</td>
    <td class="actions"><button class="alt" :disabled="busy" @click="inspect(p)">查看试卷</button>
     <button class="alt" :disabled="busy" @click="copyPaper(p)">复制组卷</button>
     <button :disabled="busy" @click="usePaper(p)">创建场次</button></td>
   </tr></tbody>
  </table>
 </section>
 <section v-if="page==='组卷'">
  <p v-if="sourceId">复制自试卷 #{{sourceId}}，保留原卷题目快照（包括现已停用的题目）。如需使用新版，请移除旧题后重新选入。保存将生成新试卷。</p>
  <div class="line">
   <button :class="{alt:!randomized}" :aria-pressed="randomized" @click="useRandom">随机组卷</button>
   <button :class="{alt:randomized}" :aria-pressed="!randomized" @click="randomized=false;show=false">手动组卷</button>
  </div>
  <template v-if="randomized">
   <p>在下方筛选题库，批量加入候选题或逐题添加。每名学生首次进入时按组随机抽题，单选、多选的选项自动打乱。续考保持原卷。</p>
   <p>选择题选项会打乱，请避开“以上都对”等依赖选项顺序的题目。</p>
   <p>按下列顺序出题，同一题型内随机排列。抽取 0 题的组不保存。每种非编程题统一分值，初始采用该题型首题分值。</p>
   <p v-if="sections.includes('编程')">展开候选题可逐题改分。不同分值分别抽取，评分项按比例调整。改分后请核对每组抽题数。</p>
   <div v-for="(t,i) in sections" :key="t" class="selected">
    <div class="line">
     <b>{{i+1}}. {{t}}</b>
     <button class="alt" :aria-label="t+'上移'" :disabled="!i" @click="moveKind(t,-1)">上移</button>
     <button class="alt" :aria-label="t+'下移'" :disabled="i===sections.length-1" @click="moveKind(t,1)">下移</button>
     <label v-if="t!=='编程'">每题分值 <input class="score" :aria-label="t+'每题分值'" v-model.trim="perType[t]" inputmode="decimal"></label>
    </div>
    <div v-for="g in groups.filter(g=>g.kind===t)" :key="g.key" class="line">
     <b v-if="t==='编程'">{{g.points>0?g.points/100+' 分':'请检查分值'}}</b>
     <label>从 {{g.available}} 题中抽取
      <input class="score" type="number" min="0" :max="g.available" :value="quotas[g.key]??1" @input="quotas[g.key]=($event.target as HTMLInputElement).valueAsNumber">
     </label>
     <span>{{(quotas[g.key]??1)===0?'不抽取':g.points>0&&Number.isInteger(quotas[g.key]??1)?'小计 '+g.points*(quotas[g.key]??1)/100+' 分':'请检查输入'}}</span>
    </div>
   </div>
   <p v-if="selected.length&&!valid" class="warn">抽题数可为 0，不能超过候选数。每卷合计 1 至 200 题，请检查抽题数与分值。</p>
  </template>
  <div class="line"><h2>{{randomized?'候选 '+selected.length+' 题 · 每人抽 '+(valid?size:'—')+' 题':'已选 '+selected.length+' 题'}}</h2><b>总分 {{total>=0&&(!randomized||valid)?total/100:'请检查分值'}}</b></div>
  <label>试卷标题<input v-model="title" maxlength="64"></label>
  <button v-if="randomized&&selected.length&&!show" class="alt" @click="expanded=!expanded">{{expanded?'收起候选题':'查看候选题并调整分值'}}</button>
  <template v-if="!randomized||expanded||show">
  <div v-for="(q,i) in ordered" :key="q.code" class="selected">
   <div>{{i+1}}. {{q.kind}}　{{q.prompt}}</div>
   <div v-if="!show" class="line">
    <b v-if="randomized&&q.kind!=='编程'">{{scoreOf(q)}} 分</b>
    <input v-else-if="!randomized" class="score" aria-label="卷面分值" v-model.trim="q.score" inputmode="decimal">
    <input v-else class="score" aria-label="卷面分值" :value="q.score" inputmode="decimal" @change="changeScore(q,($event.target as HTMLInputElement).value.trim())">
    <button v-if="!randomized" class="alt" :disabled="i===0" @click="move(i,-1)">上移</button>
    <button v-if="!randomized" class="alt" :disabled="i===selected.length-1" @click="move(i,1)">下移</button>
    <button class="alt" @click="removeCandidate(q)">移除</button>
   </div>
   <div v-else><b>{{scoreOf(q)}} 分</b>
    <p v-if="q.kind==='判断'">对　/　错</p>
    <template v-else-if="['单选','多选'].includes(q.kind)"><p v-for="(v,j) in q.options" :key="j">{{'ABCD'[j]}}. {{v}}</p></template>
    <CodeAnswer v-else-if="q.coding" :config="previewCode(q.coding,amount(q.score))" :value="initial(previewCode(q.coding,amount(q.score)))" :base="initial(previewCode(q.coding,amount(q.score)))" locked preview/>
    <textarea v-else readonly placeholder="在此作答"></textarea>
   </div>
  </div>
  </template>
  <nav><button class="alt" :disabled="!selected.length" @click="show=!show">{{show?'返回调整':randomized?'预览候选题':'学生视角预览'}}</button>
   <button class="alt" v-if="title||selected.length" :disabled="busy" @click="resetPaper">清空组卷</button>
   <button class="alt" :disabled="busy||!title.trim()||!total||!valid" @click="savePaper(false)">只保存试卷</button>
   <button :disabled="busy||!title.trim()||!total||!valid" @click="savePaper()">保存试卷并创建场次</button></nav>
 </section>
 <section v-if="page==='题库'||(page==='组卷'&&!show)">
  <div class="fields"><label>搜索课程、题号或题干<input v-model="filter"></label>
   <label>筛选课程<select v-model="course"><option value="">全部课程</option><option v-for="c in courses" :key="c">{{c}}</option></select></label>
   <label>启用状态<select v-model="availability"><option value="">全部状态</option><option value="enabled">已启用</option><option value="disabled">已停用</option></select></label>
   <label>筛选题型<select v-model="kind"><option value="">全部题型</option><option v-for="t in types" :key="t">{{t}}</option></select></label></div>
  <div class="line actions">
   <button v-if="page==='组卷'&&randomized" :disabled="!eligible.length" @click="includeMatches">加入全部匹配的可用题（{{eligible.length}}）</button>
   <b>匹配 {{visible.length}} / {{library.bank.length}} 题</b>
   <button class="alt" @click="clearFilters">重置筛选</button>
   <template v-if="pageCount>1"><button class="alt" :disabled="pageNo===1" @click="pageNo--">上一页</button>
    <span>{{pageNo}} / {{pageCount}}</span><button class="alt" :disabled="pageNo===pageCount" @click="pageNo++">下一页</button></template>
  </div>
  <p v-if="!visible.length">没有匹配的题目。可在题库手工录题或批量导入。</p>
  <table v-else><thead><tr><th>题号 / 课程</th><th>题型</th><th>题干</th><th>分值</th><th>操作</th></tr></thead>
   <tbody><tr v-for="entry in paged" :key="entry.q.code">
    <td>{{entry.q.code}}<br>{{entry.q.course}} <span class="warn" v-if="!entry.enabled">已停用</span></td><td>{{entry.q.kind}}</td><td class="prompt">{{entry.q.prompt}}</td><td>{{entry.q.points/100}}</td>
    <td v-if="page==='题库'" class="actions">
     <button class="alt" @click="detail={title:entry.q.code+' · '+entry.q.course,items:[entry.q]}">查看</button>
     <button class="alt" :disabled="busy||edit" @click="open(entry.q,entry.enabled,entry.revision)">编辑</button>
     <button class="alt" :disabled="busy||edit" @click="open(entry.q,true,0,true)">复制</button>
     <button class="alt" :disabled="busy||edit" @click="saveQuestion(entry)">{{entry.enabled?'停用':'启用'}}</button>
    </td>
    <td v-else><button :disabled="!entry.enabled||selected.some(q=>q.code===entry.q.code)" @click="add(entry.q)">{{!entry.enabled?'已停用':selected.some(q=>q.code===entry.q.code)?'已选':'选入'}}</button></td>
   </tr></tbody>
  </table>
 </section>
 <template v-if="page==='考试'">
  <section>
   <h2>{{editingPlan?'修改草稿 #'+editingPlan.id:'创建场次'}}</h2>
   <p v-if="editingPlan?.configured">本场已有判题用例。如需更换试卷，请另建场次。</p>
   <p v-if="!library.papers.length">请先在组卷页保存试卷。</p>
   <div class="fields">
    <label>试卷<select v-model="plan.paper_id" :disabled="editingPlan?.configured"><option :value="0">请选择</option><option v-for="p in library.papers" :key="p.id" :value="p.id">#{{p.id}} {{p.title}} {{p.randomized?'· 随机卷':''}} · {{p.total_cents/100}} 分</option></select></label>
    <label>考试名称<input v-model="plan.title" maxlength="64"></label>
    <label>时长（分钟）<input v-model.number="plan.minutes" type="number" min="1" max="720"></label>
    <label>允许班级<input v-model="plan.classes" placeholder="多个班级用逗号分隔"></label>
    <label>登记方式<select v-model="plan.roster_id"><option :value="null">自由登记</option><option v-for="l in library.lists" :key="l.id" :value="l.id">名单 #{{l.id}} {{l.name}}</option></select></label>
   </div>
   <div class="actions">
    <button :disabled="busy||!plan.paper_id||!plan.title.trim()||!plan.classes.trim()" @click="create">{{editingPlan?'保存修改':'创建草稿'}}</button>
    <button class="alt" v-if="editingPlan" :disabled="busy" @click="resetPlan">取消修改</button>
    <button class="alt" v-if="plan.paper_id" :disabled="busy" @click="inspectById(plan.paper_id)">预览所选试卷</button>
   </div>
  </section>
  <div class="line exam-filter">
   <strong>场次列表 · {{exams.length}}</strong>
   <input aria-label="查找场次" placeholder="搜索场次、试卷或班级" v-model="examSearch">
   <select aria-label="场次状态" v-model="stage"><option value="">全部有效场次</option><option v-for="(name,key) in statuses" :key="key" :value="key">{{name}}</option></select>
  </div>
  <p v-if="!exams.length">暂无匹配场次。已作废的草稿可通过状态筛选找回。</p>
  <section v-for="e in exams" :key="e.id" class="exam-row" :class="e.status">
   <div class="line"><h2>#{{e.id}} {{e.title}}</h2><b>{{statuses[e.status]}}</b></div>
   <p>试卷 #{{e.paper_id}} {{paperName(e.paper_id)}}　{{e.minutes}} 分钟　{{JSON.parse(e.classes).join('、')}}　{{e.roster_id?'名单 #'+e.roster_id:'自由登记'}}</p>
   <p v-if="e.ends_at">截止时间　{{new Date(e.ends_at*1000).toLocaleString('zh-CN')}}</p>
   <p v-if="e.cancelled_at">作废时间　{{new Date(e.cancelled_at*1000).toLocaleString('zh-CN')}}</p>
   <div v-if="draftOrder&&draftOrder.exam.id===e.id" class="selected">
    <b>调整本场题型顺序</b><p>保存后为本场生成新版试卷，其他场次仍使用原卷。</p>
    <div v-for="(t,i) in draftOrder.kinds" :key="t" class="line">
     <span>{{i+1}}. {{t}}</span>
     <button class="alt" :aria-label="t+'上移'" :disabled="!i||busy" @click="shiftKind(draftOrder.kinds,t,-1)">上移</button>
     <button class="alt" :aria-label="t+'下移'" :disabled="i===draftOrder.kinds.length-1||busy" @click="shiftKind(draftOrder.kinds,t,1)">下移</button>
    </div>
    <button :disabled="busy" @click="saveOrder">保存题型顺序</button>
    <button class="alt" :disabled="busy" @click="draftOrder=undefined">取消</button>
   </div>
   <div v-else class="actions">
    <button v-if="e.status==='draft'&&library.papers.some(p=>p.id===e.paper_id&&p.randomized)" class="alt" :disabled="busy||!!editingPlan||!!draftOrder" @click="editOrder(e)">调整题型顺序</button>
    <button v-if="['draft','scheduled'].includes(e.status)" :disabled="busy||editingPlan?.id===e.id" @click="advance(e)">{{e.status==='draft'?'发布试卷':'开始考试'}}</button>
    <button v-if="e.status==='draft'" class="alt" :disabled="busy||!!editingPlan" @click="fillPlan(e)">修改草稿</button>
    <button class="alt" :disabled="busy" @click="inspectById(e.paper_id)">查看试卷</button>
    <button v-if="e.status!=='cancelled'" class="alt" :disabled="busy" @click="fillPlan(e,true)">复制场次</button>
    <button v-if="e.status==='draft'||e.status==='cancelled'" class="alt" :class="{danger:e.status==='draft'}" :disabled="busy||editingPlan?.id===e.id" @click="togglePlan(e)">{{e.status==='draft'?'作废草稿':'恢复草稿'}}</button>
   </div>
  </section>
 </template>
</template>
<style scoped>
.actions button{margin:3px 5px 3px 0;font-size:14px;padding:7px 12px}
.actions .danger{color:#983824;background:#ffede6}
.exam-filter{margin-bottom:16px;justify-content:flex-start}
.exam-filter input{max-width:340px;margin-left:auto}
.exam-filter select{width:auto}
.exam-row{padding:18px 22px;overflow-wrap:anywhere;border-left:5px solid #bdcbd6}
.exam-row h2{font-size:19px}
.exam-row p{margin:8px 0 12px}
.exam-row.running{border-left-color:#147765}
.exam-row.scheduled{border-left-color:#407dba}
.exam-row.cancelled{background:#fafafa}
.draft b,.cancelled b,.ended b{color:#536377}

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

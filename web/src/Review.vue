<script setup lang="ts">
import {computed,ref,onMounted,onBeforeUnmount,defineAsyncComponent} from 'vue'
import {api} from './api'
import {filled,type Code,type Rule,type SourceFile} from './coding'
const Editor=defineAsyncComponent(()=>import('./Editor.vue'))
const props=withDefaults(defineProps<{csrf:string,portable?:boolean,prefix?:string}>(),{prefix:''})
type Note={file_id:string,line:number,text:string}
type Grade={version:number,status:string,comment:string,scores:string,notes:string,total:number|null}
type Item={ai_advice:string|null,suggestion:string|null,judge_state:string|null,judge_version:number|null,private_json:string,public_json:string,value:string,item_id:string,digest:string,answered:boolean,grade:Grade}
type Paper={student:{id:number,name:string,class_name:string,student_no:string},items:Item[],total:number|null}
type AuditEvent={action:string,details:string,created:number,attempt_id:number,item_id:string}
const exams=ref<{id:number,title:string,status:string}[]>([]),exam=ref(0),papers=ref<Paper[]>([]),events=ref<AuditEvent[]>([]),absent=ref<{student_no:string,name:string}[]>([])
const group=ref(''),filter=ref(''),anonymous=ref(false),question=ref(0),index=ref(0)
const error=ref(''),busy=ref(false),message=ref(''),fileId=ref(''),view=ref('差异')
const scores=ref<(string|number)[]>([]),notes=ref<Note[]>([]),comment=ref(''),reason=ref(''),line=ref(1),note=ref('')
const all=computed(()=>papers.value.filter(p=>!group.value||p.student.class_name===group.value))
const portablePath=ref('')
const exchange=ref<{target:string,manifest:{exam:{questions:number,case_versions:number},snapshot:{created:number,counts:{receipts:number}}}}>()
const progress=computed(()=>papers.value[0]?.items.map((it,i)=>{
 const rows=all.value.map(p=>p.items[i].grade.status)
 return {id:it.item_id,pending:rows.filter(s=>s!=='已确认').length,check:rows.filter(s=>s==='需复核').length}
})??[])
const remaining=computed(()=>progress.value.reduce((n,x)=>n+x.pending,0))
function jump(i:number,status:string){
 guard(()=>{question.value=i;filter.value=status;resume()})
}
async function pack(standard=false){
 if(!confirm('打包整个场次（含全部班级、姓名、答卷、参考答案及已保存评分）。请使用受保护的介质，后续只在一份工作库中阅卷。继续吗？'))return
 busy.value=true
 portablePath.value=error.value=''
 exchange.value=undefined
 try{
  const r=await api(url.value+(standard?'/examzip':'/portable'),'POST',{},props.csrf,undefined,180000)
  if(standard)exchange.value=r
  else portablePath.value=r.target
 }catch(e){error.value=String(e)}
 finally{busy.value=false}
}
const list=computed(()=>all.value.filter(p=>{
 const it=p.items[question.value]
 return it&&(!filter.value||(filter.value==='未作答'?!it.answered:filter.value==='待阅'?it.grade.status!=='已确认':it.grade.status===filter.value))
}))
const paper=computed(()=>list.value[index.value])
const item=computed(()=>paper.value?.items[question.value])
const q=computed(()=>item.value?JSON.parse(item.value.private_json):{})
const code=computed<Code|undefined>(()=>item.value?JSON.parse(item.value.public_json).coding:undefined)
type Ai={rule:number,cents:number,reason:string}
const ai=computed<Record<number,Ai>>(()=>Object.fromEntries((JSON.parse(item.value?.ai_advice||'[]') as Ai[]).map(a=>[a.rule,a])))
const advice=computed<(number|null)[]>(()=>JSON.parse(item.value?.suggestion||'[]'))
const rules=computed<Rule[]>(()=>q.value.coding?.rubric??[{name:'本题得分',points:q.value.points,guide:''}])
const files=computed<SourceFile[]>(()=>code.value?.mode==='多文件项目'?JSON.parse(item.value.value).files:[])
const file=computed(()=>files.value.find(f=>f.file_id===fileId.value))
const original=computed(()=>code.value?.files.find(f=>f.file_id===fileId.value)?.source??code.value?.template??'')
const source=computed(()=>file.value?.source??(code.value?filled(code.value,item.value.value):item.value.value))
const history=computed(()=>events.value.filter(e=>e.attempt_id===paper.value?.student.id&&e.item_id===item.value?.item_id))
const url=computed(()=>props.prefix+'/admin/api/exams/'+exam.value)
const count=(s:string)=>all.value.filter(p=>p.items[question.value]?.grade.status===s).length
const label=(p:Paper)=>anonymous.value?'答卷 #'+p.student.id:p.student.student_no+' '+p.student.name
const dialog=ref<HTMLDialogElement>()
const snapshot=()=>JSON.stringify([scores.value,comment.value,notes.value,reason.value,note.value])
const baseline=ref('')
const modified=computed(()=>!!item.value&&baseline.value!==snapshot())
let deferred:(()=>void)|undefined
function guard(action:()=>void){
 if(busy.value)return
 if(!modified.value){action();return}
 deferred=action
 dialog.value?.showModal()
}
defineExpose({guard})
function change(e:Event,old:string|number,go:(value:string)=>void){
 const select=e.target as HTMLSelectElement
 const value=select.value
 select.value=String(old)
 guard(()=>go(value))
}
function leave(){
 const action=deferred
 deferred=undefined
 dialog.value?.close()
 action?.()
}
async function saveAndLeave(){
 if(await save('草稿'))leave()
 else dialog.value?.close()
}
function beforeUnload(e:BeforeUnloadEvent){
 if(modified.value){e.preventDefault();e.returnValue=true}
}
onMounted(()=>window.addEventListener('beforeunload',beforeUnload))
onBeforeUnmount(()=>window.removeEventListener('beforeunload',beforeUnload))
function switchFile(id:string){
 if(fileId.value===id)return
 // An unfinished annotation belongs to the file and line where it was typed.
 if(note.value.trim())addNote()
 fileId.value=id
 line.value=1
}
function pick(i=0){
 index.value=Math.max(0,Math.min(i,list.value.length-1))
 error.value=message.value=reason.value=note.value=''
 if(!item.value)return
 const g=item.value.grade
 scores.value=JSON.parse(g.scores).map((n:number|null)=>n==null?'':n/100)
 notes.value=JSON.parse(g.notes)
 comment.value=g.comment
 fileId.value=files.value[0]?.file_id??''
 line.value=1
 baseline.value=snapshot()
}
function resume(){
 try{sessionStorage.setItem('review:'+props.prefix+exam.value,String(question.value))}catch{}
 pick(list.value.findIndex(p=>p.items[question.value]?.grade.status!=='已确认'))}
async function load(){
 busy.value=true
 try{
  const r=await api(url.value+'/review')
  const current=exams.value.find(e=>e.id===exam.value)
  if(current)current.status=r.status
  papers.value=r.papers
  absent.value=r.absent
  events.value=r.events
  try{const j=Number(sessionStorage.getItem("review:"+props.prefix+exam.value));if(papers.value[0]?.items[j])question.value=j}catch{}
  resume()
 }catch(e){error.value=String(e)}
 finally{busy.value=false}
}
function changeExam(){exchange.value=undefined;portablePath.value='';papers.value=[];absent.value=[];events.value=[];group.value=filter.value='';question.value=0;void load()}
onMounted(async()=>{
 try{
  const data=await api(props.prefix+'/admin/api/sample/monitor')
  exams.value=data.exams.filter((e:{status:string})=>['running','ended'].includes(e.status))
  exam.value=exams.value[0]?.id??0
  if(exam.value)await load()
 }catch(e){error.value=String(e)}
})
function readable(a:Item){
 const config:Code|undefined=JSON.parse(a.public_json).coding
 if(config?.mode==='多文件项目')return (JSON.parse(a.value).files as SourceFile[]).map(f=>({path:f.path,text:f.source}))
 return [{path:'',text:config?filled(config,a.value):a.value}]
}
function addNote(){
 if(!note.value.trim())return
 notes.value.push({file_id:fileId.value,line:line.value,text:note.value})
 note.value=''
}
async function save(status:string,next=false){
 if(busy.value||!item.value)return
 error.value=message.value=''
 const cents=scores.value.map(v=>v===''?null:Math.round(Number(v)*100))
 if(cents.some((n,i)=>n===null?status==='已确认':n<0||n>rules.value[i].points||!Number.isFinite(n))){
  error.value='请逐项填写有效得分，未阅项可保存草稿。';return
 }
 if(note.value.trim())addNote()
 const i=index.value,id=paper.value.student.id,it=item.value
 busy.value=true
 try{
  const result=await api(props.prefix+'/admin/api/attempts/'+id+'/grades','PUT',{version:it.grade.version,item_id:it.item_id,status,scores:cents,comment:comment.value,notes:notes.value,reason:reason.value},props.csrf)
  const target=paper.value
  it.grade=result
  target.total=target.items.every(x=>x.grade.total!=null)?target.items.reduce((n,x)=>n+x.grade.total!,0):null
  const pending=list.value.findIndex((p,j)=>j>i&&p.items[question.value].grade.status!=='已确认')
  pick(next&&list.value[i]?.student.id===id?(pending<0?i+1:pending):i)
  message.value='已保存 · '+status
  return true
 }catch(e){error.value=String(e)}
 finally{busy.value=false}
}
</script>
<template>
 <div class="review">
 <dialog ref="dialog" aria-label="未保存的阅卷修改" @cancel="deferred=undefined">
  <h2>阅卷修改尚未保存</h2>
  <p>{{paper&&label(paper)}} · {{item?.item_id}} 的分数、评语或批注有修改。</p>
  <p v-if="item?.grade.status==='已确认'">本题已确认。请返回填写修改原因并手动保存。</p>
  <nav>
   <button v-if="item?.grade.status!=='已确认'" :disabled="busy" @click="saveAndLeave">保存草稿并继续</button>
   <button class="alt" :disabled="busy" @click="leave">放弃修改</button>
   <button class="alt" :disabled="busy" @click="dialog?.close();deferred=undefined">取消切换</button>
  </nav>
 </dialog>
 <h1>阅卷与导出</h1>
 <section>
  <p v-if="!exam">暂无已开考场次。</p>
  <nav v-else>
   <select :value="exam" aria-label="阅卷场次" @change="change($event,exam,v=>{exam=Number(v);changeExam()})" :disabled="busy"><option v-for="e in exams" :key="e.id" :value="e.id">#{{e.id}} {{e.title}}</option></select>
   <button class="alt" @click="guard(load)" :disabled="busy">重新读取</button>
   <a :href="url+'/export'">成绩与评分明细 XLSX</a><a v-if="portable" :href="url+'/archive'">全场答卷 ZIP</a>
  </nav>
  <div v-if="!portable&&papers.length&&exams.find(e=>e.id===exam)?.status==='ended'">
   <div class="progress">
    <strong>离场前保存答卷 · 全场已收 {{papers.length}} 份 · 每份 {{papers[0].items.length}} 题</strong>
    <p><button :disabled="busy||modified" @click="pack(true)">导出 ExamJudge 考试包</button>　含参考答案、评分细则及已有用例，未加密。请仅供教师使用。</p>
    <div v-if="exchange" role="status" style="overflow-wrap:anywhere">
     <b>校验通过 · {{exchange.manifest.snapshot.counts.receipts}} 份 · {{exchange.manifest.exam.questions}} 题 · 用例版本 {{exchange.manifest.exam.case_versions}} 个</b>
     <p>{{new Date(exchange.manifest.snapshot.created*1000).toLocaleString()}}　{{exchange.target}}</p>
     将此文件复制到受保护的外部介质，在办公电脑上拖到 ExamJudge.exe 即可阅卷。
    </div>
    <p><a :href="url+'/archive'">下载全场答卷 ZIP</a>　包含学生逐题答案、编程源码、交卷回执和收卷清单。</p>
    重置前请从外部介质核对文件。普通 ZIP 可查看「收卷清单.txt」并抽查答案，使用 ExamJudge 改分请带走 .examzip 文件。
   </div>
   <button :disabled="busy||modified" @click="pack()">生成单场阅卷包</button>
   <small>　未安装 ExamJudge 时，可选此带程序的文件夹。请先保存修改。阅卷包包含本场所有班级的敏感数据，未加密。</small>
   <p v-if="portablePath" role="status" style="overflow-wrap:anywhere">已生成 {{portablePath}}<br>将整个文件夹复制到办公电脑本地，双击 ExamReview.exe，浏览器打开 http://127.0.0.1:8080/ 。</p>
  </div>
  <p v-if="!portable&&exam&&exams.find(e=>e.id===exam)?.status==='running'">考试尚未结束。收卷后请点「重新读取」再下载最终答卷。</p>
  <details v-if="papers.length" class="progress">
   <summary>{{group||'全部班级'}} · {{all.length}} 份答卷 · 剩余 {{remaining}} 个评分项 · 按题查看进度</summary>
   <nav v-for="(r,i) in progress" :key="r.id">
    <b>{{r.id}}</b><progress :max="all.length" :value="all.length-r.pending"></progress>
    已确认 {{all.length-r.pending}} / {{all.length}}
    <button class="alt" :disabled="!r.pending||busy" @click="jump(i,'待阅')">继续待阅 ({{r.pending}})</button>
    <button class="alt" :disabled="!r.check||busy" @click="jump(i,'需复核')">查看复核 ({{r.check}})</button>
   </nav>
  </details>
  <p v-if="absent.length">未参加 {{absent.length}} 人　<span v-if="!anonymous">{{absent.map(a=>a.student_no+' '+a.name).join('、')}}</span></p>
  <p v-if="!papers.length">当前没有已交答卷。</p>
  <nav v-else :inert="busy">
   <select aria-label="阅卷班级" :value="group" @change="change($event,group,v=>{group=v;resume()})"><option value="">全部班级</option><option v-for="g in new Set(papers.map(p=>p.student.class_name))" :key="g">{{g}}</option></select>
   <select aria-label="阅卷题号" :value="question" @change="change($event,question,v=>{question=Number(v);resume()})"><option v-for="(it,i) in papers[0].items" :key="it.item_id" :value="i">{{it.item_id}} {{JSON.parse(it.private_json).kind}}</option></select>
   <select aria-label="阅卷状态" :value="filter" @change="change($event,filter,v=>{filter=v;resume()})"><option value="">全部状态</option><option v-for="s in ['待阅','已确认','未作答','需复核','草稿']" :key="s">{{s}}</option></select>
   <label><input type="checkbox" v-model="anonymous">匿名显示</label>
   <b>待阅 {{all.length-count('已确认')}} · 已阅 {{count('已确认')}} · 需复核 {{count('需复核')}}</b>
  </nav>
  <div v-if="paper&&item" class="line" :inert="busy">
   <button :disabled="index===0" class="alt" @click="guard(()=>pick(index-1))">上一份</button>
   <select style="width:auto" aria-label="当前学生" :value="index" @change="change($event,index,v=>pick(Number(v)))"><option v-for="(p,i) in list" :key="p.student.id" :value="i">{{label(p)}}</option></select>
   <button class="alt" :disabled="index>=list.length-1" @click="guard(()=>pick(index+1))">下一份</button>
   <b>整卷 {{paper.total==null?'待阅':paper.total/100+' 分'}}</b>
   <a :href="props.prefix+'/admin/api/attempts/'+paper.student.id+'/archive'">个人答卷 ZIP</a>
   <details class="whole"><summary>查看整卷</summary>
    <article v-for="a in paper.items" :key="a.item_id">
     <b>{{a.item_id}} · {{a.grade.status}} {{a.grade.total==null?'':a.grade.total/100+' 分'}}</b>
     <p>{{JSON.parse(a.private_json).prompt}}</p>
     <div v-for="f in readable(a)" :key="f.path"><small>{{f.path}}</small><pre>{{f.text||'（空白）'}}</pre></div>
     <p v-if="a.grade.comment">评语　{{a.grade.comment}}</p>
    </article>
   </details>
  </div>
 </section>
 <p class="warn" role="alert" v-if="error">{{error}}</p><p v-if="message">{{message}}</p>
 <div v-if="paper&&item" class="workspace" :inert="busy">
  <section>
   <b>{{item.item_id}} · {{q.kind}} · {{q.points/100}} 分</b><pre>{{q.prompt}}</pre>
   <p v-for="(opt,j) in q.options.filter(Boolean)" :key="j">{{'ABCD'[Number(j)]}}. {{opt}}</p>
   <details><summary>参考答案和解析</summary><pre>{{q.answer}}
{{q.analysis}}</pre></details>
   <button v-for="f in files" :key="f.file_id" :class="{alt:fileId!==f.file_id}" @click="switchFile(f.file_id)">{{f.path}} {{code?.files.find(x=>x.file_id===f.file_id)?.source!==f.source?'●':''}}</button>
  </section>
  <section>
   <h2>学生答案　{{item.answered?'':'未作答或未改模板'}}</h2>
   <template v-if="code">
    <nav><button v-for="v in ['原稿','学生源码','差异']" :key="v" :class="{alt:view!==v}" @click="view=v">{{v}}</button></nav>
    <Editor :key="[paper.student.id,item.item_id,fileId,view].join('-')" readonly :language="code.language" :value="view==='原稿'?original:source" :original="view==='差异'?original:undefined"/>
   </template>
   <pre v-else>{{item.value}}</pre>
   <small>SHA-256　{{item.digest}}</small>
  </section>
  <section>
   <b>{{item.grade.status}} · 合计 {{(scores.reduce<number>((n,v)=>n+Math.round(Number(v||0)*100),0)/100)}} 分</b>
   <p v-if="item.judge_state">用例版本 #{{item.judge_version}} · {{item.judge_state}}。建议分不计入总分，须逐项核对。</p>
   <label v-for="(r,i) in rules" :key="i">{{r.name}} / {{r.points/100}} 分
    <button type="button" class="alt" v-if="advice[i]!=null" @click.prevent="scores[i]=Number(advice[i])/100">采用建议 {{Number(advice[i])/100}} 分</button>
    <template v-if="ai[i]">
     <button type="button" class="alt" @click.prevent="scores[i]=ai[i].cents/100">采用 AI 建议 {{ai[i].cents/100}} 分</button>
     <small>AI 复核 · {{ai[i].reason}}</small>
    </template>
    <input type="number" step=".01" min="0" :max="r.points/100" v-model="scores[i]" placeholder="待阅"><small>{{r.guide}}</small>
   </label>
   <label>评语<textarea v-model="comment" rows="2"></textarea></label>
   <button class="alt" @click="comment+='请补充边界条件。'">＋ 边界条件</button>
   <label>当前文件行号<input v-model.number="line" type="number" min="1"></label>
   <input aria-label="行批注" v-model="note" placeholder="输入行批注"><button class="alt" @click="addNote">添加批注</button>
   <p v-for="(n,i) in notes" :key="i">{{files.find(f=>f.file_id===n.file_id)?.path}} L{{n.line}} {{n.text}} <button class="alt" @click="notes.splice(i,1)">移除</button></p>
   <label v-if="item.grade.status==='已确认'||item.judge_state">{{item.grade.status==='已确认'?'修改原因（必填）':'人工接管或调整原因'}}<input v-model="reason"></label>
   <nav><button @click="save('已确认',true)">确认并下一份</button><button class="alt" @click="save('草稿')">保存草稿</button><button class="alt" @click="save('需复核')">标记复核</button></nav>
   <details><summary>评分历史（重新读取后更新）</summary><pre v-for="e in history" :key="e.created">{{JSON.parse(e.details)}}</pre></details>
  </section>
 </div>
 <details v-if="events.length"><summary>场次操作记录</summary><p v-for="(e,i) in events" :key="i">{{new Date(e.created*1000).toLocaleString()}}　{{e.action}}　{{e.item_id}} {{e.attempt_id?'答卷 #'+e.attempt_id:''}}</p></details>
 </div>
</template>
<style scoped>
dialog{border:0;border-radius:16px;padding:26px;max-width:min(540px,92vw);color:inherit}
dialog::backdrop{background:#132b4277}
.workspace{display:grid;grid-template-columns:20% minmax(0,1fr) 25%;gap:12px}
.workspace section{min-width:0;overflow-wrap:anywhere;padding:18px}
.workspace button{padding:8px;font-size:14px}
summary{cursor:pointer}
.whole[open]{width:100%;min-width:0;overflow-wrap:anywhere}
.whole article{padding:16px 0;border-bottom:1px solid #dbe4eb}
@media(max-width:1000px){.workspace{grid-template-columns:100%}}
</style>

<style scoped>.progress{margin:14px 0;padding:12px;background:#f1f7f6;border-radius:8px}.progress summary{cursor:pointer;color:#126355}.progress nav{margin-top:10px}.progress progress{accent-color:#126355}</style>

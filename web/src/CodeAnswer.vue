<script setup lang="ts">
import {filled} from './coding'
import {prepareLocal,runLocal} from './local'
import {computed,defineAsyncComponent,ref,watch,onBeforeUnmount} from 'vue'
import type {Code,Project} from './coding'
const Editor=defineAsyncComponent(()=>import('./Editor.vue'))
const props=defineProps<{config:Code,value:string,base:string,locked:boolean,preview?:boolean,localEnabled?:boolean}>()
const running=ref(false),problem=ref(''),tested=ref(''),results=ref<{status:string,actual:string}[]>([])
const preparing=ref(false),progress=ref(''),prepared=ref(false)
let task:AbortController|undefined
watch(()=>props.localEnabled&&!props.locked&&!props.preview&&!!props.config.samples?.length,async(allowed,_,cleanup)=>{
 let active=true
 cleanup(()=>{active=false;task?.abort()})
 if(!allowed){preparing.value=false;prepared.value=false;return}
 preparing.value=true
 problem.value=''
 try{await prepareLocal(props.config.language);if(active)prepared.value=true}
 catch(e){if(active)problem.value=(e as Error).message}
 finally{if(active)preparing.value=false}
},{immediate:true})
onBeforeUnmount(()=>task?.abort())
async function runSamples(){
 if(running.value||props.locked||!props.localEnabled||!props.config.samples?.length||props.preview)return
 running.value=true
 results.value=[]
 problem.value=''
 tested.value=props.value
 try{
  task=new AbortController()
  const response=await runLocal(props.config.language,filled(props.config,tested.value),props.config.samples,task.signal,s=>progress.value=s)
  prepared.value=true
  problem.value=response.error||''
  results.value=response.rows||[]
 }catch(e){problem.value=e instanceof Error&&e.name==='TimeoutError'?'等待超时，请稍后重试':(e as Error).message}
 finally{running.value=false;progress.value='';task=undefined}
}
const emit=defineEmits<{change:[value:string,immediate:boolean]}>()
const previewValue=ref('')
const project=computed<Project>(()=>JSON.parse(previewValue.value||props.value))
const active=computed(()=>props.config.files.find(f=>f.file_id===project.value.active_file_id)!)
const source=computed(()=>project.value.files.find(f=>f.file_id===active.value.file_id)?.source??active.value.source)
function pending(id:string){
 const before:Project=JSON.parse(props.base)
 return project.value.files.find(f=>f.file_id===id)?.source!==before.files.find(f=>f.file_id===id)?.source
}
function open(id:string,close=false){
 if(props.locked&&!props.preview)return
 const p=project.value
 const tabs=close?p.open_file_ids.filter(t=>t!==id):Array.from(new Set([...p.open_file_ids,id]))
 if(!tabs.length)return
 const value=JSON.stringify({...p,open_file_ids:tabs,active_file_id:close?(id===p.active_file_id?tabs[0]:p.active_file_id):id})
 if(props.preview)previewValue.value=value
 else emit('change',value,true)
}
function update(value:string){
 if(!active.value.editable||props.locked)return
 const id=active.value.file_id
 const files=project.value.files.filter(f=>f.file_id!==id)
 files.push({file_id:id,source:value})
 emit('change',JSON.stringify({...project.value,files}),false)
}
function reset(){
 if(!confirm('确定重置当前文件的全部修改？'))return
 if(props.config.mode==='多文件项目')update(active.value.source)
 else emit('change',props.config.template,true)
}
function blank(key:string,e:Event){
 emit('change',JSON.stringify({...JSON.parse(props.value),[key]:(e.target as HTMLTextAreaElement).value}),false)
}
</script>
<template>
 <p>{{config.mode}} · {{config.language}} {{config.version}}</p>
 <pre v-if="config.input||config.output||config.example">{{[config.input,config.output,config.example].filter(Boolean).join('\n')}}</pre>
 <span v-for="rule in config.dimensions" :key="rule.name">{{rule.name}} {{rule.points/100}} 分　</span>
 <div v-if="config.mode==='程序补全'">
  <pre>{{config.template}}</pre>
  <label v-for="m in config.template.matchAll(/\{\{(blank_\d+)\}\}/g)" :key="m[1]">{{m[1]}}
   <textarea :readonly="locked" rows="3" :value="JSON.parse(value)[m[1]]??''" @input="blank(m[1],$event)"></textarea>
  </label>
 </div>
 <div v-else-if="config.mode==='多文件项目'" class="project">
  <aside><b>项目文件</b>
   <button v-for="f in config.files" :key="f.file_id" :class="{alt:f!==active}" :title="f.path" @click="open(f.file_id)"><span v-if="f.path.includes('/')">{{f.path.slice(0,f.path.lastIndexOf('/')+1)}}</span>{{f.editable?'':'🔒 '}}{{f.path.split('/').pop()}}{{pending(f.file_id)?' ●':''}}</button>
  </aside>
  <div style="min-width:0">
   <span v-for="id in project.open_file_ids" :key="id">
    <button :class="{alt:active.file_id!==id}" @click="open(id)">{{config.files.find(f=>f.file_id===id)?.path.split('/').pop()}}{{pending(id)?' ●':''}}</button>
    <button class="alt" v-if="project.open_file_ids.length>1" @click="open(id,true)">×</button>
   </span>
   <Editor :language="config.language" :value="source" :model-id="active.file_id" :readonly="locked||!active.editable" @change="update"/>
   <button v-if="active.editable" :disabled="locked" class="alt" @click="reset">重置当前文件</button>
  </div>
 </div>
 <template v-else>
  <Editor :language="config.language" :value="value" :readonly="locked" @change="emit('change',$event,false)"/>
  <button class="alt" :disabled="locked" @click="reset">重置到模板</button>
 </template>
 <section v-if="config.language!=='Solidity'&&config.samples?.length" class="samples" data-testid="self-test">
  <div class="line">
   <button v-if="!preview" type="button" :disabled="locked||running||preparing||!localEnabled" @click="runSamples">{{preparing?'正在准备本地环境…':running?(progress||'本机运行中…'):'运行公开用例'}}</button>
   <button type="button" class="alt" v-if="running" @click="task?.abort()">停止自测</button>
   <span v-if="!preview" aria-live="polite">{{!localEnabled?'教师尚未开启本地自测':config.language+(prepared?' 本地环境已就绪':' 在本机浏览器运行')}}</span>
   <strong>学生自测 · 不计分</strong>
   <span aria-live="polite" v-if="results.length">通过 {{results.filter(r=>r.status==='通过').length}} / {{results.length}}</span>
  </div>
  <p v-if="problem" style="white-space:pre-wrap;overflow-wrap:anywhere" role="alert" class="warn">{{problem}}</p>
  <p v-if="(problem||results.length)&&tested&&value!==tested" class="warn">代码已修改，当前结果来自修改前的版本，请重新运行。</p>
  <details v-for="(sample,i) in config.samples" :key="i" :open="i===0||!!results[i]&&results[i].status!=='通过'">
   <summary>公开用例 {{i+1}}　<b v-if="results[i]" :class="{warn:results[i].status!=='通过'}">{{results[i].status}}</b></summary>
   <div class="compare">
    <div>输入<pre>{{sample.input||'（空）'}}</pre></div>
    <div>预期输出<pre>{{sample.expected||'（空）'}}</pre></div>
    <div v-if="results[i]">实际输出<pre>{{results[i].actual||'（空）'}}</pre></div>
   </div>
  </details>
 </section>
</template>
<style scoped>
.samples{margin:14px 0;padding:14px;border:1px solid #cadad7;border-radius:8px}
.samples summary{cursor:pointer;padding:10px 0}
.samples details{border-bottom:1px solid #dce5e4}
.compare{display:grid;grid-template-columns:repeat(auto-fit,minmax(155px,1fr));gap:12px}
.compare pre{white-space:pre-wrap;overflow-wrap:anywhere;max-height:190px;overflow:auto;background:#f2f6f9;padding:10px}
.project{display:grid;grid-template-columns:minmax(152px,22%) minmax(0,1fr);gap:12px}
.project button{font-size:14px;padding:7px}
aside button span{display:block;font-size:11px;opacity:.8}
aside button{display:block;width:100%;text-align:left;overflow-wrap:anywhere}
@media(max-width:720px){.project{display:block}}
</style>

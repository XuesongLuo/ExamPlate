<script setup lang="ts">
import {computed,defineAsyncComponent,ref} from 'vue'
import type {Code,Project} from './coding'
const Editor=defineAsyncComponent(()=>import('./Editor.vue'))
const props=defineProps<{config:Code,value:string,base:string,locked:boolean,preview?:boolean}>()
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
</template>
<style scoped>
.project{display:grid;grid-template-columns:minmax(152px,22%) minmax(0,1fr);gap:12px}
.project button{font-size:14px;padding:7px}
aside button span{display:block;font-size:11px;opacity:.8}
aside button{display:block;width:100%;text-align:left;overflow-wrap:anywhere}
@media(max-width:720px){.project{display:block}}
</style>

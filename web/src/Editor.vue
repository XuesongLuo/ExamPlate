<script setup lang="ts">
import {ref,inject,type ComputedRef,onMounted,onBeforeUnmount,watch} from 'vue'
import * as monaco from 'monaco-editor/esm/vs/editor/editor.api'
import 'monaco-editor/esm/vs/editor/contrib/find/browser/findController.js'
import 'monaco-editor/esm/vs/editor/contrib/folding/browser/folding.js'
import 'monaco-editor/esm/vs/editor/contrib/bracketMatching/browser/bracketMatching.js'
import 'monaco-editor/esm/vs/basic-languages/solidity/solidity.contribution.js'
import 'monaco-editor/esm/vs/basic-languages/java/java.contribution.js'
import 'monaco-editor/esm/vs/basic-languages/python/python.contribution.js'
import 'monaco-editor/esm/vs/basic-languages/cpp/cpp.contribution.js'
import Worker from 'monaco-editor/esm/vs/editor/editor.worker?worker'

const props=defineProps<{value:string,language:string,readonly?:boolean,original?:string,modelId?:string}>()
const emit=defineEmits<{change:[value:string]}>()
const examStatus=inject<ComputedRef<string>>('examStatus')
const container=ref<HTMLElement>(),panel=ref<HTMLElement>()
let editor:monaco.editor.IStandaloneCodeEditor|undefined
let diff:monaco.editor.IStandaloneDiffEditor|undefined
const models=new Map<string,monaco.editor.ITextModel>()
const views=new Map<string,monaco.editor.ICodeEditorViewState|null>()
let locked=false,active='',size=16
const language=()=>({'C++':'cpp',Solidity:'sol',Java:'java',Python:'python'} as Record<string,string>)[props.language]??'plaintext'
function model(key:string,value:string){
 let m=models.get(key)
 if(!m){
  m=monaco.editor.createModel(value,language())
  models.set(key,m)
  m.onDidChangeContent(()=>{if(!locked&&!props.readonly&&active===key)emit('change',m!.getValue())})
 }else if(m.getValue()!==value){locked=true;m.setValue(value);locked=false}
 return m
}
function sync(){
 const id=props.modelId??'main'
 if(editor&&active!==id)views.set(active,editor.saveViewState())
 const changed=id!==active
 active=id
 const m=model(id,props.value)
 if(editor){
  if(changed){editor.setModel(m);editor.restoreViewState(views.get(id)??null)}
  editor.updateOptions({readOnly:props.readonly??false})
 }else diff?.setModel({original:model('original:'+id,props.original??''),modified:m})
}
function zoom(step:number){size=Math.max(12,Math.min(30,size+step));(editor??diff)?.updateOptions({fontSize:size})}
const expanded=ref(false)
function documentIsFull(){return document.fullscreenElement===panel.value}
function full(){if(document.fullscreenElement)void document.exitFullscreen();else void panel.value?.requestFullscreen()}
onMounted(()=>{
 self.MonacoEnvironment={getWorker:()=>new Worker()}
 const opts:monaco.editor.IStandaloneEditorConstructionOptions={automaticLayout:true,fontSize:size,minimap:{enabled:false},quickSuggestions:false,suggestOnTriggerCharacters:false,wordBasedSuggestions:'off',parameterHints:{enabled:false},renderValidationDecorations:'off',scrollBeyondLastLine:false,readOnly:props.readonly,model:null}
 if(props.original!==undefined)diff=monaco.editor.createDiffEditor(container.value!,{...opts,readOnly:true,ignoreTrimWhitespace:false})
 else editor=monaco.editor.create(container.value!,opts)
 sync()
})
watch(()=>[props.modelId,props.value,props.readonly,props.original],sync)
onBeforeUnmount(()=>{editor?.dispose();diff?.dispose();models.forEach(m=>m.dispose())})
</script>
<template>
 <div class="editor-panel" ref="panel" @fullscreenchange="expanded=documentIsFull()">
  <div v-if="expanded&&examStatus" class="full-status">{{examStatus}}</div>
  <div class="tools"><b>{{language()}}　{{readonly?'只读':'可编辑'}}</b>
   <button type="button" class="alt" @click="zoom(-1)">A−</button>
   <button type="button" class="alt" @click="zoom(1)">A+</button>
   <button type="button" class="alt" @click="full">{{expanded?'退出全屏':'全屏'}}</button>
  </div>
  <div class="codebox" ref="container"></div>
 </div>
</template>
<style scoped>
.editor-panel{background:white;min-width:0}
.codebox{height:410px;border:1px solid #cbdae4;overflow:hidden}
.full-status{display:none}
.editor-panel:fullscreen{display:flex;flex-direction:column}
.editor-panel:fullscreen .full-status{display:block;background:#102f41;color:white;font-weight:600;padding:10px 18px;overflow-wrap:anywhere}
.editor-panel:fullscreen .codebox{height:auto;flex:1;min-height:0}
.tools{display:flex;align-items:center;gap:8px;margin-bottom:8px}
.tools button{padding:5px 12px}
</style>

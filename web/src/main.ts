import { createApp } from 'vue'
import Teacher from './Teacher.vue'
import Student from './Student.vue'
import './style.css'
import './layout.css'

const root = document.querySelector<HTMLElement>('#app')!
if(root.dataset.role==='teacher'||root.dataset.boot==='yes'){
  createApp(root.dataset.role === 'teacher' ? Teacher : Student).mount(root)
}

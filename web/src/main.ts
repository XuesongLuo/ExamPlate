import { createApp } from 'vue'
import Teacher from './Teacher.vue'
import Student from './Student.vue'
import './style.css'
import './layout.css'

const root = document.querySelector<HTMLElement>('#app')!
createApp(root.dataset.role === 'teacher' ? Teacher : Student).mount(root)

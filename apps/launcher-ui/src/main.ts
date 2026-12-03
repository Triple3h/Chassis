import { createApp } from 'vue'
import { createPinia } from 'pinia'
import App from './App.vue'
import DetachedApp from './DetachedApp.vue'
import './styles/app.css'

// 独立插件窗口：同一个 UI 包，按 URL 参数进简化布局（requirements §3.1「独立窗口」）
const detached = new URLSearchParams(location.search).get('detached') === '1'
createApp(detached ? DetachedApp : App)
  .use(createPinia())
  .mount('#app')

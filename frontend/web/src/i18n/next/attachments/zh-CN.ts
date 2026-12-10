import type { OneForm } from '@/i18n/en'
import type en from './en'

const zhCN: OneForm<typeof en> = {
  open: '打开 {{name}}',
  download: '下载',
  downloadName: '下载 {{name}}',
  prev: '上一个文件（←）',
  next: '下一个文件（→）',
  counter: '{{n}} / {{count}}',
  zoomIn: '按全宽显示',
  zoomOut: '显示全图',
  close: '关闭',
  loading: '正在读取…',
  failed: '读不到 {{name}}，再试一次',
  cut: '这是 {{size}} 里的前 {{shown}}；其余的请下载。',
}
export default zhCN

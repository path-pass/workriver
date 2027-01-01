import { useApiText } from '../api/text'
import type { Machine } from '../api/wire'
import { useMachinesText } from '../machines/text'
import { useProjectsText } from './text'

/** W2a and W12 require a ready destination. W13 can stay on the original machine even offline. */
export function useMachineOptions(machines: Machine[], harness: string, current?: string | null, reopen = false) {
  const { t: status, lang } = useMachinesText()
  const { t: api } = useApiText()
  const { t } = useProjectsText()
  const reason = (m: Machine) => {
    if (current === m.id) return t('w2a.current')
    if (!m.connected) {
      if (!m.ever_connected) return status('never')
      if (m.heard_at_ms === null) return status('down')
      return status('cut', { time: new Date(m.heard_at_ms).toLocaleString(lang) })
    }
    if (!m.harnesses.some(h => h.harness === harness)) {
      return api(current === undefined || reopen ? 'codes.work_lead_missing' : 'codes.projects_manager_missing', { machine: m.name, harness })
    }
  }
  const active = machines.filter(m => m.state === 'active')
  if (reopen) active.sort((a, b) => Number(b.id === current) - Number(a.id === current))
  return active.map(m => {
    if (reopen && current === m.id) return { value: m.id, label: t('reopen.original', { machine: m.name }), disabled: false }
    const why = reason(m)
    return { value: m.id, label: why ? `${m.name} · ${why}` : m.name, disabled: !!why }
  })
}

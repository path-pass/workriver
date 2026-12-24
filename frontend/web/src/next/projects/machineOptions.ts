import { useApiText } from '../api/text'
import type { Machine } from '../api/wire'
import { useMachinesText } from '../machines/text'
import { useProjectsText } from './text'

/** W2a and W12 show the reason beside every unavailable destination. */
export function useMachineOptions(machines: Machine[], harness: string, current?: string | null) {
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
      return api(current === undefined ? 'codes.work_lead_missing' : 'codes.projects_manager_missing', { machine: m.name, harness })
    }
  }
  return machines.filter(m => m.state === 'active').map(m => {
    const why = reason(m)
    return { value: m.id, label: why ? `${m.name} · ${why}` : m.name, disabled: !!why }
  })
}

// The bundled documents' own text (client.md 2): dictionaries beside them, in the three
// languages the page ships, picked by the system's languages.
import en from './i18n/en.js'
import ja from './i18n/ja.js'
import zhCN from './i18n/zh-CN.js'

const all = { en, ja, 'zh-CN': zhCN }

/** The dictionary for `languages`, the first one there is; English when none is. */
export function pick(languages = navigator.languages) {
  for (const l of languages) {
    if (all[l]) return all[l]
    const base = l.split('-')[0]
    if (base === 'zh') return all['zh-CN']
    if (all[base]) return all[base]
  }
  return en
}

/** The text of `key` in `dict` with `{name}` filled from `vars`; English when `dict` has none. */
export function t(dict, key, vars = {}) {
  let s = dict[key] ?? en[key] ?? key
  for (const [k, v] of Object.entries(vars)) s = s.replaceAll(`{${k}}`, String(v))
  return s
}

/** Every key of every dictionary: the three must have the same. */
export const dictionaries = all

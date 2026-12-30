// The settings (client.md 2): the page service's address, and why its page is not shown. Its one
// command is the client's `url_set`; what it shows, the client tells it (`workriver-settings`).
import { pick, said, t } from './i18n.js'
import { told } from './told.js'

const dict = pick()
const $ = id => document.getElementById(id)
const [form, url, line, open, back] = ['form', 'url', 'said', 'open', 'back'].map($)

$('title').textContent = t(dict, 'settings.title')
$('label').textContent = t(dict, 'settings.url')
open.textContent = t(dict, 'settings.open')
back.textContent = t(dict, 'settings.back')

/** The address the client last said it keeps: the field follows it, and what is typed stays. */
let kept = null

function show(state) {
  if (state.url !== kept) {
    kept = state.url
    url.value = kept ?? ''
  }
  back.hidden = !state.page
  say(state.said || !kept || state.page ? said(dict, state.said) : t(dict, 'settings.opening'), Boolean(state.said))
}

function say(text, wrong) {
  line.textContent = text
  line.classList.toggle('wrong', wrong)
}

/** Sets the address (or, with none, leaves the settings); one refused is said. */
async function set(address) {
  try {
    await window.__TAURI_INTERNALS__.invoke('url_set', { url: address })
  } catch (e) {
    say(e === 'address' ? t(dict, 'settings.address') : t(dict, 'settings.not_kept', { why: String(e) }), true)
  }
}

form.addEventListener('submit', e => {
  e.preventDefault()
  set(url.value)
})
back.addEventListener('click', () => set(null))
told('workriver-settings', show)
url.focus()

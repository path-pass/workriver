import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, it, vi } from 'vitest'
import i18n from 'i18next'
import '@/i18n'
import '@/i18n/next'
import { SignInPage } from './SignInPage'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

it.each([
  ['en', 'workriver account password NAME --data DIR'],
  ['zh-CN', 'workriver account password 账号名 --data 数据目录'],
  ['ja', 'workriver account password アカウント名 --data データディレクトリ'],
])('form_shows_the_setup_command_in_%s', async (lang, command) => {
  const previous = i18n.language
  const host = document.createElement('div')
  const root = createRoot(host)
  try {
    await i18n.changeLanguage(lang)
    act(() => root.render(<SignInPage onSignedIn={vi.fn()} />))
    expect(host.querySelector('code')?.textContent).toBe(command)
  } finally {
    act(() => root.unmount())
    await i18n.changeLanguage(previous)
  }
})

it('form_sends_one_body_and_forgets_the_password', async () => {
  const host = document.body.appendChild(document.createElement('div'))
  const root = createRoot(host)
  const done = vi.fn()
  let answer!: (r: Response) => void
  const pending = new Promise<Response>(ok => { answer = ok })
  const post = vi.spyOn(window, 'fetch').mockReturnValue(pending)
  try {
    act(() => root.render(<SignInPage onSignedIn={done} />))
    const form = host.querySelector('form')!
    expect(form).not.toBeNull()
    expect(form.hasAttribute('action')).toBe(false)
    const user = form.querySelector<HTMLInputElement>('[autocomplete="username"]')!
    const password = form.querySelector<HTMLInputElement>('[autocomplete="current-password"]')!
    expect(password.type).toBe('password')
    expect(user.labels?.length).toBe(1)
    expect(password.labels?.length).toBe(1)
    user.value = ' Name '
    password.value = 'synthetic fixture phrase'
    const submit = () => form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }))
    act(() => { expect(submit()).toBe(false) })
    act(() => { expect(submit()).toBe(false) })
    expect(post).toHaveBeenCalledTimes(1)
    expect(JSON.parse(post.mock.calls[0]![1]!.body as string)).toEqual({ name: ' Name ', password: 'synthetic fixture phrase' })
    await act(async () => { answer(new Response('{}', { status: 401 })) })
    expect(user.value).toBe(' Name ')
    expect(password.value).toBe('')
    expect(document.activeElement).toBe(password)
    expect(host.querySelector('[role=alert]')?.textContent).toBe('Check your account name and password.')
    expect(done).not.toHaveBeenCalled()
  } finally {
    post.mockRestore()
    act(() => root.unmount())
    host.remove()
  }
})

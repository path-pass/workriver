// The new page's texts (docs/design/next/page.md 21.4): one i18next namespace per folder of
// src/next/, each in its own folder here with three files, en.ts, zh-CN.ts and ja.ts, so that
// slices built at once never edit one file. They join the one i18next of `@/i18n` (whose
// formatters and language switch both pages use) under the namespace `next.<folder>`.
//
// A namespace is found by its folder: adding one is adding its folder.
import i18n from 'i18next'
import { useMemo } from 'react'
import { useT } from '@/i18n'

type Dict = { [k: string]: string | Dict }
const files = import.meta.glob<{ default: Dict }>('./*/{en,zh-CN,ja}.ts', { eager: true })

/** Every namespace, by its folder, with its three languages. */
export const NAMESPACES: Record<string, Record<'en' | 'zh-CN' | 'ja', Dict>> = {}
for (const [path, mod] of Object.entries(files)) {
  const [, ns, lang] = /^\.\/([^/]+)\/(en|zh-CN|ja)\.ts$/.exec(path)!
  ;(NAMESPACES[ns] ??= {} as Record<'en' | 'zh-CN' | 'ja', Dict>)[lang as 'en' | 'zh-CN' | 'ja'] = mod.default
}
for (const [ns, langs] of Object.entries(NAMESPACES)) {
  for (const [lang, dict] of Object.entries(langs)) i18n.addResourceBundle(lang, `next.${ns}`, dict, true, true)
}

/** A dictionary's keys as dotted paths; a plural's `_one`/`_other` is the key without them. */
export type Keys<T, P extends string = ''> = {
  [K in keyof T & string]: T[K] extends string ? `${P}${K extends `${infer B}_${'one' | 'other'}` ? B : K}` : Keys<T[K], `${P}${K}.`>
}[keyof T & string]

/** What a translation takes: values to put in, `count` for a plural. */
export type Values = Record<string, string | number | undefined>

// The old page's dictionaries type i18next's keys; the new page's are typed here, by `Keys<D>`.
const loose = (key: string, values?: Values): string => (i18n.t as unknown as (k: string, v?: Values) => string)(key, values)

/** The translator of one namespace, typed by its English dictionary, with the formatters. */
export function useText<D>(ns: string) {
  // useT re-renders on a change of language: `lang` is in it.
  const rest = useT()
  return useMemo(() => ({ ...rest, t: (key: Keys<D>, values?: Values) => loose(`next.${ns}:${key as string}`, values) }), [rest, ns])
}

/** A namespace's text outside React (a refusal's words, a document title). */
export function text<D>(ns: string, key: Keys<D>, values?: Values): string {
  return loose(`next.${ns}:${key as string}`, values)
}

/** Whether a namespace has `key` (a refusal's code, which the dictionary may not name). */
export function hasText(ns: string, key: string): boolean {
  return i18n.exists(`next.${ns}:${key}`)
}

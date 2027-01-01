import { memo, useEffect, useState, type ComponentProps, type ReactNode } from 'react'
import type Markdown from '@/content/Markdown'
import { visible } from '@/content/visible'
import { contentLang } from '@/i18n'
import { FailedRead } from './frames'

// A row coming back into view draws at once. Unlike React.lazy, keep only a successful
// import: a failed read belongs to that attempt, so a new view or "try again" can load it.
type Renderer = { default: typeof Markdown }
let loaded: Renderer | undefined

export function useMarkdown() {
  const [view, setView] = useState<Renderer | { error: unknown } | undefined>(loaded)
  useEffect(() => {
    if (view) return
    let gone = false
    import('@/content/Markdown').then(
      module => {
        loaded = module
        if (!gone) setView(module)
      },
      error => !gone && setView({ error }),
    )
    return () => { gone = true }
  }, [view])
  return [view, () => setView(loaded)] as const
}

// A conversation's chips read their names themselves: parse again only when the text changes.
export const MarkdownView = memo(function MarkdownView({ loading, ...props }: ComponentProps<typeof Markdown> & { loading?: ReactNode }) {
  const [view, retry] = useMarkdown()

  if (view && 'default' in view) return <view.default {...props} />
  if (!view && loading) return loading
  return (
    <>
      <p className="whitespace-pre-wrap" lang={contentLang(props.text)}>{visible(props.text)}</p>
      {view && <FailedRead error={view.error} retry={retry} />}
    </>
  )
})

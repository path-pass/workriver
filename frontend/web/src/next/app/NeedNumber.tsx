// A needs-you number (page.md 4): on a project's row, an intent's row, beside "all projects"
// (the other projects' sum) and on the narrow bar's "projects". None at zero or before an
// answer has it; past 99 it is "99+".
import { cn } from '@/lib/utils'
import { NEED } from './roles'
import { useAppText } from './text'

export function NeedNumber({ count, className }: { count: number | undefined; className?: string }) {
  const { num } = useAppText()
  if (count === undefined || count <= 0) return null
  return (
    <span className={cn(NEED, className)} data-need="">
      {count > 99 ? '99+' : num(count)}
    </span>
  )
}

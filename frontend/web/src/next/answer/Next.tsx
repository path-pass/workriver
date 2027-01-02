// "Next to answer" (page.md 5.4, "After the answer"): where the order leads (app/order.ts) once
// nothing is left to do on the page, in the place of the button that answered.
import { useContext, useLayoutEffect, useRef } from 'react'
import { cn } from '@/lib/utils'
import { Button } from '@/ui/primitives/button'
import { OrderContext } from '../app/order'
import { rightNow } from '../app/route'
import { RowTitle } from '../attention/Inbox'
import { goToNeed } from '../attention/shared'
import { typing } from '../lib/keys'
import { Stays } from '../lib/Stays'
import { useAnswerText } from './text'

export function Next({ className }: { className?: string }) {
  const { t } = useAnswerText()
  const next = useContext(OrderContext)!.next
  const button = useRef<HTMLButtonElement>(null)
  const there = next !== undefined
  const was = useRef(there)
  // The keyboard goes on from the answer given in this block, and from nowhere else: what is opened
  // has it on its title. WebKit leaves it on nothing after a press of the pointer.
  useLayoutEffect(() => {
    const at = document.activeElement!
    if (there && !was.current && (at === document.body || (button.current!.closest('section')!.contains(at) && !typing(at)))) button.current!.focus()
    was.current = there
  }, [there])
  return (
    <Stays className={cn('mt-auto', next && className)}>
      {next && (
        <Button
          ref={button} size="sm" variant={next.kind === 'message' ? 'outline' : 'default'} className="rounded-sm" data-next=""
          // What is held down, or clicked twice, was meant for what stood here before.
          onKeyDown={e => e.repeat && e.preventDefault()} onClick={e => e.detail < 2 && goToNeed(next, rightNow())}
        >
          {t(next.kind === 'message' ? 'nextRead' : 'next')}<span className="sr-only">: <RowTitle r={next} /></span>
        </Button>
      )}
    </Stays>
  )
}

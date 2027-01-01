// The old page's rows of Needs you that sound (its `Inbox`), and its hook that plays for them.
import { useEffect, useRef } from 'react'
import type { Inbox } from './select'
import { rowPlayer, soundWanted, useAllowSound, type Sounding } from './sound'

/** The groups whose new rows make the sound: what waits on the user. Gaps and Not urgent
 *  block nobody, so they stay quiet. A decision on a gate holds only what the user wrote
 *  there: their own act, not news. A conversation's row stays while it has unread words, so
 *  it sounds as each of them: a new word is a new row, reading one is not. An agent's row is
 *  its wait (since when it waits): the same agent waiting again is a new row, even when no
 *  read saw it working between. */
const SOUNDING = ['blocking', 'machines', 'decisions', 'messages'] as const
export const soundingRows = (box: Inbox): Sounding[] => SOUNDING.flatMap(g => box[g]
  .filter(r => !(r.kind === 'decision' && r.node?.kind === 'gate'))
  .flatMap((r): Sounding[] => {
    if (r.words) return r.words.map(w => ({ key: `${r.key}:${w}`, once: `${r.key}:${w}` }))
    const once = `${r.key}@${r.since}`
    return [{ key: r.kind === 'agent' ? once : r.key, once }]
  }))

/** The sound for new rows of Needs you. */
export function useRowSound(box: Inbox | null) {
  const play = useRef(rowPlayer())
  useEffect(() => { if (box) void play.current(soundingRows(box), soundWanted()) }, [box])
  useAllowSound()
}

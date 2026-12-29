import { useEffect, useState } from 'react'

/** How long a view waits for a late read whose answer would move what it draws, in ms: a read that does not answer has no end of its own. */
const WAIT = 2000

/** Whether that long has passed since the view opened. */
export function useWaited(): boolean {
  const [waited, setWaited] = useState(false)
  useEffect(() => {
    const t = setTimeout(() => setWaited(true), WAIT)
    return () => clearTimeout(t)
  }, [])
  return waited
}

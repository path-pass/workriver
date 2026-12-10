// The code view's rows, off the page's thread (rows.ts): files in, their rows out, tagged with
// the request's number, which the page matches to its request.
import type { FileChange } from '../api/types'
import { rowsOf } from './rows'

const scope = self as unknown as { onmessage: ((e: MessageEvent<{ n: number; files: FileChange[]; first: number }>) => void) | null; postMessage(m: unknown): void }

scope.onmessage = e => {
  const { n, files, first } = e.data
  scope.postMessage({ n, rows: rowsOf(files, first) })
}

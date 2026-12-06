/** A path with its query, leaving out the values that are not there. */
export function withQuery(path: string, q: Record<string, string | undefined>): string {
  const s = new URLSearchParams()
  for (const [k, v] of Object.entries(q)) if (v !== undefined) s.set(k, v)
  const text = s.toString()
  return text ? `${path}?${text}` : path
}

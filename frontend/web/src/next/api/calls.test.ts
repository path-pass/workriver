import { beforeEach, describe, expect, it, vi } from 'vitest'

const sent: { how: string; path: string; body?: unknown }[] = []
vi.mock('./client', () => ({
  http: () => ({
    get: async (path: string) => (sent.push({ how: 'get', path }), { items: [] }),
    bytes: async (path: string) => (sent.push({ how: 'bytes', path }), new ArrayBuffer(0)),
    post: async (path: string, body?: unknown) => (sent.push({ how: 'post', path, body }), {}),
    postForm: async (path: string, body: FormData) => (sent.push({ how: 'form', path, body }), {}),
  }),
}))
const calls = { ...(await import('./calls')), ...(await import('./conversation')) }

beforeEach(() => void sent.splice(0))

describe('a post (page.md 14.2)', () => {
  const to = { channel: 'intent' as const, id: 'i1', root: 'm1' }

  it('without files is the JSON body: its place, its root, at most one recipient, its text and its draft id', async () => {
    await calls.post({ to, recipient: 'agent:a1', text: 'hi', draft: 'd1', files: [] })
    expect(sent).toEqual([{ how: 'post', path: '/api/chat/post', body: { place: 'intent:i1', root: 'm1', to: 'agent:a1', text: 'hi', draft: 'd1' } }])
  })

  it('with files is multipart: the same JSON in the part `post`, then one part `file` per file, named', async () => {
    const files = [new File(['a'], 'a.txt'), new File(['b'], '图.png')]
    await calls.post({ to: { channel: 'project', id: 'p1' }, text: 'see', draft: 'd2', files })
    const [s] = sent
    expect(s!.how).toBe('form')
    const form = s!.body as FormData
    expect(JSON.parse(form.get('post') as string)).toEqual({ place: 'project:p1', root: null, to: null, text: 'see', draft: 'd2' })
    expect(form.getAll('file').map(f => (f as File).name)).toEqual(['a.txt', '图.png'])
  })
})

describe('the reads and writes of a conversation', () => {
  it('a file is read as bytes, by its id', async () => {
    await calls.attachment('f1')
    expect(sent).toEqual([{ how: 'bytes', path: '/api/attachments/f1' }])
  })

  it('names typed are one read, comma-separated', async () => {
    await calls.names('p1', ['i14', 'i14#5'])
    expect(sent[0]!.path).toBe('/api/names?project=p1&names=i14%2Ci14%235')
  })

  it('mark read names the place, the thread and the position', async () => {
    await calls.markRead({ channel: 'intent', id: 'i1', root: 'm1' }, 7)
    expect(sent).toEqual([{ how: 'post', path: '/api/chat/read', body: { place: 'intent:i1', root: 'm1', upto: 7 } }])
  })
})

describe('a line’s diff (R17)', () => {
  it('is read by the line, the whole line or one commit, and on from a page’s position', async () => {
    await calls.lineDiff('l1')
    await calls.lineDiff('l1', { commit: 'c'.repeat(40) })
    await calls.lineDiff('l1', { after: 'pos' })
    expect(sent.map(s => s.path)).toEqual(['/api/lines/l1/diff', `/api/lines/l1/diff?commit=${'c'.repeat(40)}`, '/api/lines/l1/diff?after=pos'])
  })
})

import { describe, expect, it } from 'vitest'
import { ROOT, treeOf } from './tree'

const PATHS = [
  { path: 'src/z.ts', status: 'M' },
  { path: 'README.md', status: 'M' },
  { path: 'src/lib/a.ts', status: 'A' },
  { path: 'docs/x.md', status: 'D' },
]

describe('the tree of changed files', () => {
  it('folders first, then files, each by name; a file keeps its state and its place in the reading', () => {
    const t = treeOf(PATHS)
    expect(t.nodes.get(ROOT)!.children).toEqual(['docs/', 'src/', 'README.md'])
    expect(t.nodes.get('src/')!.children).toEqual(['src/lib/', 'src/z.ts'])
    expect(t.nodes.get('src/lib/a.ts')).toMatchObject({ name: 'a.ts', folder: false, status: 'A', file: 2 })
    expect(t.folders.sort()).toEqual(['docs/', 'src/', 'src/lib/'])
  })

  it('a filter keeps the files whose path holds it, in any case, and their folders', () => {
    const t = treeOf(PATHS, 'LIB')
    expect(t.nodes.get(ROOT)!.children).toEqual(['src/'])
    expect(t.nodes.get('src/')!.children).toEqual(['src/lib/'])
    expect(treeOf(PATHS, 'nothing').nodes.get(ROOT)!.children).toEqual([])
  })
})

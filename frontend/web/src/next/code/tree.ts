// The tree of a reading's changed files (page.md 5.2: "only show changed" always on), from the
// first page's list of every changed path, and its filter.

/** A folder or a changed file of the tree. A folder's id ends with "/"; the root's is "". */
export interface TreeNode {
  id: string
  name: string
  folder: boolean
  /** Folders first, then files, each by name. */
  children: string[]
  /** A file's: git's state of its change, and its place in the reading's list of files. */
  status?: string
  file?: number
}

export const ROOT = ''

export interface Tree {
  nodes: Map<string, TreeNode>
  /** Every folder, to be drawn open. */
  folders: string[]
}

const byName = (nodes: Map<string, TreeNode>) => (a: string, b: string) => {
  const x = nodes.get(a)!
  const y = nodes.get(b)!
  return x.folder !== y.folder ? (x.folder ? -1 : 1) : x.name < y.name ? -1 : x.name > y.name ? 1 : 0
}

/** The tree of `paths` (in the reading's order), only the files whose path holds `q` (any case), and their folders. */
export function treeOf(paths: readonly { path: string; status: string }[], q = ''): Tree {
  const nodes = new Map<string, TreeNode>([[ROOT, { id: ROOT, name: '', folder: true, children: [] }]])
  const wanted = q.trim().toLowerCase()
  paths.forEach(({ path, status }, file) => {
    if (wanted && !path.toLowerCase().includes(wanted)) return
    const parts = path.split('/')
    let parent = ROOT
    parts.slice(0, -1).forEach((name, k) => {
      const id = `${parts.slice(0, k + 1).join('/')}/`
      if (!nodes.has(id)) {
        nodes.set(id, { id, name, folder: true, children: [] })
        nodes.get(parent)!.children.push(id)
      }
      parent = id
    })
    nodes.set(path, { id: path, name: parts[parts.length - 1]!, folder: false, children: [], status, file })
    nodes.get(parent)!.children.push(path)
  })
  const order = byName(nodes)
  for (const n of nodes.values()) n.children.sort(order)
  return { nodes, folders: [...nodes.values()].filter(n => n.folder && n.id !== ROOT).map(n => n.id) }
}

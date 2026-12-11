// The tree of a reading's changed files (page.md 5.2): whole from the first page, filtered by
// what is typed, every folder open; the picked file drawn with the ink mark. A click on a file
// puts the diff at it. Keyboard by @headless-tree (as the old page's tree): arrows move, Enter
// picks. Names are text another wrote: drawn through `visibleStrict`, as paths are.
import { useEffect, useMemo, useState } from 'react'
import { hotkeysCoreFeature, selectionFeature, syncDataLoaderFeature } from '@headless-tree/core'
import { useTree } from '@headless-tree/react'
import { ChevronRight, Ellipsis } from 'lucide-react'
import { cn } from '@/lib/utils'
import { visible, visibleStrict } from '@/content/visible'
import { CopyButton } from '@/ui/CopyButton'
import { Input } from '@/ui/primitives/input'
import { Popover, PopoverContent, PopoverTrigger } from '@/ui/primitives/popover'
import { PICKED } from '../app/roles'
import { useOpenBox } from '../chat/openBox'
import { pathText } from './pick'
import { useCodeText } from './text'
import { ROOT, treeOf, type TreeNode } from './tree'

const STATUS_TONE: Record<string, string> = { A: 'text-[color:var(--add)]', D: 'text-[color:var(--del)]' }

/** A file's menu (5.2): its path alone, into the open box or copied, as a code span. */
function FileMenu({ path }: { path: string }) {
  const { t } = useCodeText()
  const add = useOpenBox()
  const [open, setOpen] = useState(false)
  const text = pathText(path)
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <button type="button" aria-label={t('tree.menu', { path: visibleStrict(path) })} className="mr-1 flex h-4 w-5 flex-none items-center justify-center rounded-sm text-ink-2 opacity-0 group-hover:opacity-100 hover:bg-sunken focus-visible:opacity-100 aria-expanded:opacity-100" data-file-menu="">
          <Ellipsis aria-hidden size={12} />
        </button>
      </PopoverTrigger>
      <PopoverContent align="start" className="flex w-52 flex-col p-1 text-xs">
        {add && (
          <button type="button" className="rounded-sm px-2 py-1.5 text-left hover:bg-sunken" onClick={() => (add(text), setOpen(false))}>
            {t('tree.addPath')}
          </button>
        )}
        <CopyButton text={text} label={t('tree.copyPath')} />
      </PopoverContent>
    </Popover>
  )
}

/** A node asked for after the tree changed shape: none of its own. */
const gone = (id: string): TreeNode => ({ id, name: '', folder: false, children: [] })

/** `more`: how many changed files after `paths` the first page does not list (a bound of the tree's rows). */
export function FileTree({ paths, more, picked, onFile }: { paths: { path: string; status: string }[]; more: number; picked: string | null; onFile: (file: number) => void }) {
  const { t } = useCodeText()
  const [q, setQ] = useState('')
  const tree = useMemo(() => treeOf(paths, q), [paths, q])
  const [expanded, setExpanded] = useState(tree.folders)
  useEffect(() => setExpanded(tree.folders), [tree])
  const view = useTree<TreeNode>({
    rootItemId: ROOT,
    state: { expandedItems: expanded, selectedItems: picked ? [picked] : [] },
    setExpandedItems: setExpanded,
    // The picked file is the view's: a click on a file puts the diff there.
    setSelectedItems: () => {},
    indent: 14,
    // The row's aria-label (the library's `getProps`): drawn as the name is.
    getItemName: item => visibleStrict(item.getItemData().name),
    isItemFolder: item => item.getItemData().folder,
    dataLoader: { getItem: id => tree.nodes.get(id) ?? gone(id), getChildren: id => tree.nodes.get(id)?.children ?? [] },
    onPrimaryAction: item => {
      const f = item.getItemData().file
      if (f !== undefined) onFile(f)
    },
    features: [syncDataLoaderFeature, selectionFeature, hotkeysCoreFeature],
  })
  useEffect(() => view.rebuildTree(), [view, tree])
  const status = (s: string) => (['A', 'M', 'D', 'T'].includes(s) ? t(`status.${s}` as never) : visible(s))
  return (
    <div className="flex min-h-0 flex-col" data-tree="">
      <div className="flex-none p-2">
        <Input value={q} onChange={e => setQ(e.target.value)} placeholder={t('tree.filter')} aria-label={t('tree.filter')} className="h-7 text-xs" />
      </div>
      {tree.nodes.get(ROOT)!.children.length === 0 ? (
        <p className="px-3 py-2 text-xs text-ink-2">{q ? t('tree.noMatch') : t('noFiles')}</p>
      ) : (
        <div {...view.getContainerProps(t('tree.label'))} className="min-h-0 flex-1 overflow-y-auto pb-2 text-xs">
          {view.getItems().map(item => {
            const n = item.getItemData()
            if (!n.name) return null
            const on = !n.folder && n.id === picked
            return (
              <div key={item.getId()} className={cn('group relative flex items-center', on && PICKED)} data-file-row={n.folder ? undefined : n.id}>
                <button
                  {...item.getProps()}
                  type="button"
                  className={cn('flex min-w-0 flex-1 items-center gap-1 py-0.5 pr-1 text-left hover:bg-sunken', on && 'picked-title')}
                  style={{ paddingLeft: 8 + item.getItemMeta().level * 14 }}
                >
                  {n.folder ? (
                    <ChevronRight aria-hidden size={12} className={cn('flex-none text-ink-2 transition-transform', item.isExpanded() && 'rotate-90')} />
                  ) : (
                    <span className={cn('w-3 flex-none text-center font-mono text-[10px]', STATUS_TONE[n.status!] ?? 'text-ink-2')} title={status(n.status!)} aria-label={status(n.status!)}>
                      {visible(n.status!)}
                    </span>
                  )}
                  <span className="min-w-0 truncate font-mono">{visibleStrict(n.name)}{n.folder && '/'}</span>
                </button>
                {!n.folder && <FileMenu path={n.id} />}
              </div>
            )
          })}
        </div>
      )}
      {more > 0 && (
        <p className="flex-none border-t border-line px-3 py-1.5 text-xs text-ink-2" data-more-paths="">
          {t('tree.morePaths', { count: more })}
        </p>
      )}
    </div>
  )
}

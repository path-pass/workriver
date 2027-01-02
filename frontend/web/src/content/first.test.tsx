// The first sentence of a topic (page.md 7.1): what of a text stands as its heading.
import { renderToStaticMarkup } from 'react-dom/server'
import { expect, it } from 'vitest'
import { CHAT_MARKDOWN, TOPIC_MARKDOWN } from '@/next/chat/refs'
import { headingText } from './first'
import MarkdownView from './Markdown'

function blocksOf(text: string, extend: typeof CHAT_MARKDOWN) {
  const host = document.createElement('div')
  host.innerHTML = renderToStaticMarkup(<MarkdownView text={text} extend={extend} webLinks />)
  return { host, blocks: [...host.firstElementChild!.children] }
}

/** What is drawn as the heading and what after it, block by block. */
function drawn(text: string) {
  const { host, blocks } = blocksOf(text, TOPIC_MARKDOWN)
  const first = blocks[0]!.classList.contains('md-first') ? blocks.shift()! : undefined
  expect(host.querySelectorAll('.md-first').length).toBe(first ? 1 : 0)
  return { first: first?.textContent, rest: blocks.map(b => b.textContent!.trim()), links: first ? [...first.querySelectorAll('a')].map(a => a.getAttribute('href')) : [] }
}
const long = 'a word, '.repeat(21)

it.each<[string, string, string | undefined, string[]]>([
  ['English', 'The parser keeps each row once. It reads them back after a restart.', 'The parser keeps each row once.', ['It reads them back after a restart.']],
  ['Chinese, one too short to stand alone', '好的！我先改解析器。然后跑测试。', '好的！我先改解析器。', ['然后跑测试。']],
  ['Japanese, its closing bracket with it', '「テストは全部通りましたか？」次へ進みます。', '「テストは全部通りましたか？」', ['次へ進みます。']],
  ['a heading', '## Delivery note\n\nIt is done. All of it.', 'Delivery note', ['It is done. All of it.']],
  ['a wholly bold line', '**Done: the parser**\nIt reads each row. Once.', 'Done: the parser', ['It reads each row. Once.']],
  ['bold words are no line of their own', '**Done**, and it reads each row. Once.', 'Done, and it reads each row.', ['Once.']],
  ['a list', '- The parser keeps each row once. Yes.\n- Two', undefined, ['The parser keeps each row once. Yes.\nTwo']],
  ['code', '```\nmake it. Now.\n```', undefined, ['make it. Now.']],
  ['a version number and an abbreviation at the start', 'E.g. version 0.2.1 reads it. The next one does not.', 'E.g. version 0.2.1 reads it.', ['The next one does not.']],
  ['an address and a file', 'It is at https://example.invalid/a.b?c=d and in `a. b`. Read both.', 'It is at https://example.invalid/a.b?c=d and in a. b.', ['Read both.']],
  ['no stop: the paragraph', 'The parser, the cache\nand the sync loop\n\nAll three are done. Yes.', 'The parser, the cache\nand the sync loop', ['All three are done. Yes.']],
  ['no stop in over 160 characters', long, undefined, [long.trim()]],
  ['a stop in emphasis is none', 'It keeps *each. row.* and reads it. Once.', 'It keeps each. row. and reads it.', ['Once.']],
  ['11 columns, one too few', 'abcdefghij. Rest of it here.', 'abcdefghij. Rest of it here.', []],
  ['12 columns', 'abcdefghijk. Rest of it here.', 'abcdefghijk.', ['Rest of it here.']],
  ['12 columns of full width', '一二三四五。然后跑测试。', '一二三四五。', ['然后跑测试。']],
  ['one sentence: nothing after it', 'Is it worth a dependency?', 'Is it worth a dependency?', []],
])('%s', (_, text, first, rest) => {
  expect(drawn(text)).toMatchObject({ first, rest })
})

it('a link in it is a link, also where its address stands two paragraphs later', () => {
  const { first, rest, links } = drawn('See [the plan][1] before you start. Then begin.\n\nA second paragraph.\n\n[1]: https://example.invalid/plan')
  expect([first, rest, links]).toEqual(['See the plan before you start.', ['Then begin.', 'A second paragraph.'], ['https://example.invalid/plan']])
})

it('a long run of stops that ends nothing is read once, not once a stop', () => {
  const text = '.'.repeat(60_000) + 'x'
  const start = performance.now()
  expect(drawn(text)).toMatchObject({ first: undefined, rest: [text] })
  expect(performance.now() - start).toBeLessThan(2000)
})

it.each(['\u00a0', '\u3000', '\u2028', '\u2029', '\ufeff', '\v', '\f', '\r', '\r\n', '&#xFEFF;', '&#13;', '&#xD;'])('%j where the heading ends is drawn as in any message', sign => {
  // All that is drawn, but for what alone is dropped between two sentences.
  const said = (text: string, extend: typeof CHAT_MARKDOWN) => blocksOf(text, extend).blocks.map(b => b.textContent).join('').replace(/[ \t\n]/g, '')
  expect(blocksOf(`This is long enough. ${sign}OK`, TOPIC_MARKDOWN).blocks.map(b => b.className)).toEqual(['md-first', ''])
  for (const rest of [`${sign}OK`, `${sign}[a link](https://example.invalid/)`, sign]) {
    const text = `This is long enough. ${rest}`
    expect(said(text, TOPIC_MARKDOWN)).toBe(said(text, CHAT_MARKDOWN))
  }
})

it.each([
  ['the first sentence', 'The **parser** keeps `each row` once. It reads them back.', 'The parser keeps each row once.'],
  ['a heading', '## Delivery note\n\nIt is done. All of it.', 'Delivery note'],
  ['its links by their words, its references as written', 'See [the plan](https://example.invalid/) of <#task:t1> first. Then begin.', 'See the plan of <#task:t1> first.'],
  ['neither: the first line that says something', '\n```\nmake it. Now.\n```', 'make it. Now.'],
  ['a list: its first line', '- The parser is done\n- Two', 'The parser is done'],
  ['a line too long for one is cut', long, `${long.slice(0, 160)}…`],
  ['nothing', '', ''],
])('as text: %s', (_, text, said) => {
  expect(headingText(text)).toBe(said)
})

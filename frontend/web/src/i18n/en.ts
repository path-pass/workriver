// English UI text, in i18next's format: `{{name}}` is a variable, `_one` / `_other` are
// plural forms picked by `count`. This file defines the key set (see i18next.d.ts).

/** The key set for a language with one plural form (Chinese, Japanese): the `_one` keys left out. */
export type OneForm<T> = { [K in keyof T as K extends `${string}_one` ? never : K]: T[K] extends string ? string : OneForm<T[K]> }

export const en = {
  rail: {
    noteMore: 'Show more',
    noteLess: 'Show less',
  },
  choice: {
    pick: 'Options',
    answer: 'Answer',
    addNote: 'Add a note',
    withNote: 'say why',
    chose: 'Chose: {{label}}',
    noteNeeded: 'Why (needed for this answer)',
    needNote: 'This answer needs a note saying why.',
    other: 'None of these',
    otherHint: 'say what instead',
    otherNote: 'What to do instead (needed for this answer)',
    otherNeedNote: 'This answer needs a note saying what to do instead.',
    problemHint: 'say what is wrong',
    problemNote: 'What is wrong, or why it cannot be decided (needed for this answer)',
    problemNeedNote: 'This answer needs a note saying what is wrong, or why it cannot be decided.',
  },
  attach: {
    mdImage: 'Image: {{name}}',
    mdDiagram: 'Diagram',
    mdDiagramUnsupported: 'This kind of Mermaid diagram is not supported here.',
    mdDiagramChars: 'This diagram has {{actual}} characters, exceeding the limit of {{limit}}.',
    mdDiagramWord: 'The longest word in this diagram has {{actual}} characters, exceeding the limit of {{limit}}.',
    mdDiagramWeight: 'This diagram has a weight of {{actual}}, exceeding the limit of {{limit}}.',
    mdDiagramFailed: 'This diagram could not be drawn; its text is below.',
  },
  steps: {
    copy: 'Copy command',
    copied: 'Copied',
  },
  who: {
    writing: '{{name}}, writing now',
  },
}

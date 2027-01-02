// What the keyboard is in may go away under it, or be off while its answer is on its way: a form
// that was sent, an "Undo" that was pressed. The browser then puts the keyboard at the page's
// start; here it stays at what came in its place.
import { Component, createRef, type ReactNode } from 'react'

// A class: only `getSnapshotBeforeUpdate` sees where the keyboard was before the page changes.
export class Stays extends Component<{ children: ReactNode; className?: string }> {
  private box = createRef<HTMLDivElement>()
  override getSnapshotBeforeUpdate() {
    return this.box.current!.contains(document.activeElement)
  }
  override componentDidUpdate(_: unknown, __: unknown, had: boolean) {
    if (had && document.activeElement!.matches('body, :disabled')) this.box.current!.focus()
  }
  override render() {
    return <div ref={this.box} tabIndex={-1} className={this.props.className}>{this.props.children}</div>
  }
}

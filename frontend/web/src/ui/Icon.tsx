// The icon set, and the marks made of it.
import { Ban, Bot, Check, ChevronRight, Circle, Clock, Copy, Crown, DraftingCompass, ExternalLink, Eye, EyeOff, FlaskConical, FlaskConicalOff, GitCommitHorizontal, GitMerge, Hand, ImagePlus, Link2, MessageSquare, Pencil, Plus, Rocket, Scale, Server, SquareTerminal, Telescope, X, type LucideIcon } from 'lucide-react'
import { cn } from '@/lib/utils'
import { Tip } from './Tip'

// Who raised it is an icon; so is the state of a piece of work. All from lucide, one size, one stroke.
const ICONS: Record<string, LucideIcon> = {
  check: Check,
  ring: Circle,
  pen: Pencil,
  later: Clock,
  agent: Bot,
  manager: Crown,
  'gate-deploy': Rocket,
  'gate-test': Hand,
  'gate-decide': Scale,
  design: DraftingCompass,
  research: Telescope,
  machine: Server,
  blind: EyeOff,
  link: ExternalLink,
  copy: Copy,
  permalink: Link2,
  terminal: SquareTerminal,
  talk: MessageSquare,
  attach: ImagePlus,
  plus: Plus,
  untested: FlaskConicalOff,
  dropped: Ban,
  no: X,
  commit: GitCommitHorizontal,
  merge: GitMerge,
  // Every review has the one icon; which kind it is, the node's text says.
  'code-review': Eye,
  test: FlaskConical,
  chev: ChevronRight,
}

export function Icon({ name, className }: { name: string; className?: string }) {
  const Glyph = ICONS[name] ?? Circle
  return <Glyph aria-hidden size={16} strokeWidth={1.5} className={cn('ic', className)} />
}

/** An icon that says something by itself: named for assistive tech, explained on hover. */
export function Mark({ name, label }: { name: string; label: string }) {
  return (
    <Tip text={label}>
      <span role="img" aria-label={label} className="inline-flex flex-none"><Icon name={name} className="size-3.5" /></span>
    </Tip>
  )
}

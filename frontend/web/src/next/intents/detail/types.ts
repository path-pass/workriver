// The work of an intent as a task's panel draws it, whatever the service's rows call things: shapes.ts makes it.
import type { Attachment, External, GateResult, ReceiptCode, Said, Suggestion } from '../../api/wire'
import type { Choice } from '@/content/choice/surface'
import type { Kinded } from '../kinds'

/**
 * implement  work an agent does
 * review     a look at that work
 * gate       work only the user can do, which an agent cannot continue without
 */
export type TaskKind = 'implement' | 'review' | 'gate';

/**
 * done         finished
 * running      an agent is on it now
 * todo         handed out, not started
 * waiting      gates only: the user has not done it yet
 * dropped      no longer needed (kept, never deleted); nothing waits on it
 */
export type TaskState = 'done' | 'running' | 'todo' | 'waiting' | 'dropped';

/**
 * open       reported, not decided
 * accepted   to be fixed
 * rejected   will not be fixed
 * deferred   later
 * revised    to be fixed in the way the decision's note gives
 * replaced   a corrected list came in its place: no read has it, the page keeps it while the user's text is there
 */
export type FindingState = 'open' | 'accepted' | 'rejected' | 'deferred' | 'revised' | 'scheduled' | 'done' | 'dropped' | 'replaced';

/** One problem a review found. */
export interface Finding {
  id: string;
  /** Its level and its place within it, `P2-1`. */
  name: string;
  severity: string;
  problem: string;
  /** What happens if it is left. */
  impact: string;
  /** Where it shows. */
  evidence: string[];
  /** What the agent that found it suggests be decided. */
  recommendation?: Suggestion;
  /** Its id in the user's own bug or task system. */
  external?: External;
  state: FindingState;
  /** The decision's note. */
  note?: string;
  /** Whose the decision is (`decider`: the agent's name, also of one that is closed), and when; what it was before the user changed it. */
  decidedBy?: 'user' | 'agent';
  decider?: string;
  decidedAt?: string;
  decidedBefore?: Exclude<FindingState, 'done' | 'dropped' | 'replaced'>;
  /** Tasks it caused. */
  leadsTo: string[];
  files?: Attachment[];
  /** What was added to it since, oldest first. */
  notes?: Note[];
}

/** Something added later to what a task asks, or to a finding: by whom, when, what. */
export interface Note {
  id: string;
  /** The name its author is shown by, and whether that is the user. */
  by: string;
  you?: boolean;
  at: string;
  text: string;
  files?: Attachment[];
}

/** A check run on a piece of work: the command and its result, e.g. "12 passed". */
export interface Evidence {
  command: string;
  /** Not there when the agent did not say it. */
  result?: 'passed' | 'failed';
  summary: string;
  files?: Attachment[];
}

/** An answer the user gave to a gate. */
export interface Answer {
  /** Its record's; none of one given in this page that is not read yet. */
  id?: string;
  result: GateResult;
  /** The option picked, of an answer to a question. */
  picked?: string;
  note?: string;
  at: string;
  files: Attachment[];
  /** Why it did not take effect. */
  refused?: ReceiptCode;
  /** What became of the message that tells the teamlead. */
  said?: Said;
  /** That message, whole. */
  told?: string;
}

/** The tasks of an intent; `lead`: its teamlead's name; `read`: whether they were read, so that one not among them is not here. */
export interface Unit {
  id: string;
  project: string;
  tasks: Task[];
  lead?: string;
  /** Why its open findings wait for the user, if they do: said so for the intent, or no teamlead runs. */
  yours?: 'said' | 'noLead';
  read: boolean;
  /** Why the shown task takes no addition, or is not dropped, if so (W39, W38). */
  late: { add?: Late; drop?: Late };
  abandoned?: true;
}

/** Done or dropped, the intent over, or its team not at work; of a finding: replaced. */
export type Late = 'done' | 'dropped' | 'intent' | 'team' | 'replaced';

/** One piece of work handed to one agent (implement, review) or to the user (gate). */
export interface Task {
  id: string;
  kind: TaskKind;
  /** The record's own kind: its words and its icon (kinds.ts). */
  its: Kinded;
  state: TaskState;
  /** The name the page draws for its id, `i14#5`. */
  name: string;
  title: string;
  agent: string | null;
  /** Its line's. */
  branch?: string;
  /** The tasks it comes after. */
  after: string[];
  /** Who made it and when; when it was started and first delivered. */
  times?: { by?: string; you: boolean; made: string; started?: string; delivered?: string };
  /** When its delivery was last corrected: what shows is the latest. */
  amended?: string;
  /** Who said it is no longer needed, when, and why. */
  dropped?: { by: string; you: boolean; at: string; why: string };
  /** Done without seeing other work (notes, evidence, other findings): an independent view. */
  blind?: boolean;
  /** Its agent: the harness and the model it said. */
  trace?: Trace;
  input: {
    text: string;
    /** Which findings of which reviews the work answers. */
    causes: { review: string; findings: string[] }[];
    /** Requirements added to what it asks since it was recorded, oldest first. */
    notes: Note[];
    /** A review: the task whose changes it looks at, and at which commit. */
    of?: string;
    sha?: string;
    /** A review: it started on a delivery that was amended since. */
    readEarlier?: boolean;
    /** A gate: a task before it was dropped. */
    predecessorDropped?: boolean;
    /** A gate that offers options: a question. */
    choice?: Choice;
    /** A gate that asks or has asked: the designs and research it asks about, as they were delivered when it began to wait; `amended`: one was amended after that. */
    asks?: { task: string; title: string; note?: string; whole?: string; amended?: boolean }[];
  };
  /** A delivered design: whether the user confirmed it, in which gate, what stands in its place and what is at work on a newer version. */
  standing?: { gate?: string; confirmed?: boolean; amended?: boolean; replacedBy?: string; atWork?: string };
  output: {
    /** Of a review: what was found. */
    findings?: Finding[];
    /** Of a gate: every answer written, oldest first. */
    answers?: Answer[];
    /** The delivery note, or its beginning with the message (`whole`) that has it all. */
    note?: string;
    whole?: string;
    /** The delivery's. */
    files?: Attachment[];
    /** The commands run to check the work, and what came of them. */
    evidence: Evidence[];
  };
}

/** Which harness and model did a task (a part absent: not known, not given). */
export interface Trace {
  harness?: string;
  model?: string;
  /** What it was started with, when it runs another. */
  asked?: string;
}

// The scripted harness of the product-path case (docs/design/next/product-path.md 3): the one
// test double. It speaks Claude Code's print mode as the adapter reads it (sidecar.md 5B.1) and
// acts only through the agents' command line and git, by the document's rules. It keeps nothing
// between turns. What it is not written for ends it, with the reason on stderr.
import { execFileSync, spawnSync } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { appendFileSync, openSync, readSync } from 'node:fs'
import { join } from 'node:path'
import { createInterface } from 'node:readline'

const VERSION = '2.1.340'
const GIT = 'git -c user.name=Case -c user.email=case@example.invalid'

if (process.argv.includes('--version')) {
  console.log(`${VERSION} (Claude Code)`)
  process.exit(0)
}

/** The case's own directory, given by `bin/claude` (fixture.ts). */
const T = process.argv[2]!

/**
 * Holds here until the test lets it go: a named pipe, of which one byte is read, which the test
 * writes once it has seen on the page a state that the next command ends (product-path.md 3, holds).
 */
const hold = (at: string) => readSync(openSync(join(T, 'holds', at), 'r'), Buffer.alloc(1))

const write = (frame: object) => process.stdout.write(`${JSON.stringify(frame)}\n`)

/** One block of the model's output: its start on the stream, then its whole `assistant` frame. */
function block(content: object) {
  const id = randomUUID()
  write({ type: 'stream_event', event: { type: 'message_start', message: { id } } })
  write({ type: 'stream_event', event: { type: 'content_block_start', index: 0, content_block: content } })
  write({ type: 'assistant', message: { id, role: 'assistant', content: [content] } })
  write({ type: 'stream_event', event: { type: 'content_block_stop', index: 0 } })
}

/** Runs `command` as its Bash tool would, reports it and its result, and gives what it printed. */
function run(command: string): string {
  const id = `toolu_${randomUUID()}`
  block({ type: 'tool_use', id, name: 'Bash', input: { command } })
  const done = spawnSync('/bin/sh', ['-c', command], { encoding: 'utf8' })
  const content = `${done.stdout}${done.stderr}`
  appendFileSync(join(T, 'claude.log'), `$ ${command}\n${content}`)
  const failed = done.status !== 0
  write({ type: 'user', message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: id, content, is_error: failed }] } })
  if (failed) throw new Error(`${command}\n${content}`)
  return done.stdout.trim()
}

/** What `pattern` finds in `text`: its one group. */
function read(text: string, pattern: RegExp): string {
  const found = pattern.exec(text)?.[1]
  if (found === undefined) throw new Error(`${pattern} is not in:\n${text}`)
  return found
}

interface Prompt {
  head: string
  text: string
  brief: string
}

/** The first rule of the role whose "when" matches is carried out; its name, or none. */
type Rules = (p: Prompt) => string | undefined

const manager: Rules = ({ head, text, brief }) => {
  if (head.includes('about merge_request')) {
    hold('M1')
    const intent = read(head, /reply: --intent (\S+)/)
    run(`workriver chat post --intent ${intent} --to teamlead --text 'merge now'`)
    return 'M1'
  }
  if (text === 'The team is closed: the intent can be done.') {
    hold('M2')
    const intent = read(head, /reply: --intent (\S+)/)
    const project = read(brief, /the manager of project (\S+)/)
    run(`workriver intent done ${intent} --text 'Second line merged.'`)
    run(`workriver chat post --project ${project} --to human --text 'i1 is done: notes.txt has its second line.'`)
    return 'M2'
  }
}

const teamlead: Rules = ({ head, text, brief }) => {
  const intent = read(brief, /the teamlead of intent (\S+)/)
  const base = read(brief, /"notes" {2}base "([^"]+)"/)
  const tree = `${read(brief, /"notes" {2}base "[^"]+" {2}worktrees "([^"]+)"/)}/second-line`
  if (text === 'This intent is delegated to you.') {
    hold('L1')
    const repository = read(brief, /(\S+) "notes" {2}base/)
    run(`${GIT} -C ${base} worktree add ${tree} -b feat/second-line main`)
    const line = read(run(`workriver line add ${intent} --title 'Second line' --repository ${repository} --branch feat/second-line --base main --worktree ${tree}`), /^line (\S+) open/)
    const task = read(run(`workriver task add ${intent} --kind implement --title 'Add the second line' --line ${line} --text 'Append the line two to notes.txt and commit it.'`), /^task (\S+)/)
    run(`workriver task add ${intent} --kind gate --title 'Read notes.txt' --line ${line} --after ${task} --text 'Open notes.txt on the branch feat/second-line and pass if it ends with two.'`)
    const worker = read(run(`workriver agent start ${intent} w-impl --harness claude --dir ${tree}`), /^agent (\S+)/)
    run(`workriver task assign ${task} ${worker}`)
    return 'L1'
  }
  const worker = /from agent (\S+) \(worker\)/.exec(head)?.[1]
  if (worker !== undefined) {
    const generation = read(run(`workriver agent show ${worker}`), /generation (\d+)/)
    run(`workriver agent close ${worker} --generation ${generation}`)
    return 'L2'
  }
  const gate = /task (\S+) \S+ gate /.exec(brief)?.[1]
  if (gate !== undefined && head.includes('from workriver ') && head.includes(`about task ${gate} `) && run(`workriver task show ${gate}`).startsWith(`task ${gate} answered pass`)) {
    const line = read(brief, /line (\S+) open /)
    const sha = run(`${GIT} -C ${tree} rev-parse HEAD`)
    run(`workriver line close ${line} --text 'notes.txt has its second line.'`)
    run(`workriver merge request ${line} --branch feat/second-line --sha ${sha}`)
    return 'L3'
  }
  if (/from agent \S+ \(manager\)/.test(head) && text === 'merge now') {
    const [, request, sha] = /(\S+) intent \S+ repository \S+ line \S+ "[^"]+" sha "(\w+)" requested/.exec(brief) ?? []
    if (request === undefined) throw new Error(`no merge request is requested in:\n${brief}`)
    run(`${GIT} -C ${base} merge --ff-only ${sha}`)
    run(`workriver merge done ${request} --sha ${sha} --how fast_forward`)
    run(`${GIT} -C ${base} worktree remove ${tree}`)
    run(`workriver team finish ${intent} --text 'notes.txt has its second line, merged by fast-forward.'`)
    return 'L4'
  }
}

const worker: Rules = ({ head, text }) => {
  const task = /about task (\S+)/.exec(head)?.[1]
  if (task !== undefined && text.split('\n', 1)[0] === 'Assigned to you.') {
    run(`workriver task start ${task}`)
    run(`printf 'two\\n' >> notes.txt`)
    run(`${GIT} add notes.txt`)
    run(`${GIT} commit -m 'Add the second line'`)
    run(`workriver task evidence ${task} --command 'grep -c . notes.txt' --result 2`)
    run(`workriver task deliver ${task} --text 'Added the line two to notes.txt.'`)
    return 'W1'
  }
}

const ROLES: [string, Rules][] = [
  [', the manager of ', manager],
  [', the teamlead of ', teamlead],
  [', a worker of ', worker],
]

/** The first line of a brief: who this agent is. */
const role = (brief: string) => brief.split('\n', 1)[0]!

/** One turn: `brief`, the rule, one text block, one `result`. */
function turn(uuid: string, content: string) {
  write({ type: 'command_lifecycle', state: 'started', command_uuid: uuid })
  const brief = run('workriver brief')
  const rules = ROLES.find(([words]) => role(brief).includes(words))?.[1]
  if (rules === undefined) throw new Error(`no role in: ${role(brief)}`)
  const [head = '', ...rest] = content.split('\n')
  const said = rules({ head, text: rest.join('\n').trim(), brief }) ?? 'no rule'
  block({ type: 'text', text: said })
  write({ type: 'result', subtype: 'success', is_error: false, result: said, usage: { input_tokens: 0, output_tokens: 0 } })
}

for await (const line of createInterface({ input: process.stdin })) {
  const frame = JSON.parse(line)
  if (frame.type === 'control_request' && frame.request.subtype === 'initialize') {
    // Before "up" no turn is open: this `brief` is reported nowhere.
    if (role(execFileSync('workriver', ['brief'], { encoding: 'utf8' })).includes(', the teamlead of ')) hold('teamlead')
    const response = { claude_code_version: VERSION, models: [{ value: 'default', displayName: 'Default', description: '' }] }
    write({ type: 'control_response', response: { subtype: 'success', request_id: frame.request_id, response } })
  } else if (frame.type === 'user') {
    turn(frame.uuid, frame.message.content)
  } else {
    throw new Error(`a frame the case has no answer for: ${line}`)
  }
}

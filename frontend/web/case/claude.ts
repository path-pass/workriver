// The scripted harness of the product-path case (docs/design/next/product-path.md 3): the one
// test double. It speaks Claude Code's print mode as the adapter reads it (sidecar.md 5B.1) and
// acts only through the agents' command line and git, by the document's rules. It keeps nothing
// between turns. What the work is, is the case's own (`T/story.json`, fixture.ts). What it is not
// written for ends it, with the reason on stderr.
import { execFileSync, spawnSync } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { once } from 'node:events'
import { appendFileSync, openSync, readFileSync, readSync } from 'node:fs'
import { join } from 'node:path'
import { createInterface } from 'node:readline'
import type { Hold, Story } from './fixture'

const VERSION = '2.1.340'
const GIT = 'git -c user.name=Case -c user.email=case@example.invalid'

if (process.argv.includes('--version')) {
  console.log(`${VERSION} (Claude Code)`)
  process.exit(0)
}

/** The case's own directory, given by `bin/claude` (fixture.ts). */
const T = process.argv[2]!
const story: Story = JSON.parse(readFileSync(join(T, 'story.json'), 'utf8'))
/** Its folder, by its path: the user may have made it anew since the turn before. */
const DIR = process.cwd()
const input = createInterface({ input: process.stdin })[Symbol.asyncIterator]()

/**
 * Holds here until the test lets it go: a named pipe, of which one byte is read, which the test
 * writes once it has seen on the page a state that the next command ends (product-path.md 3, holds).
 */
const hold = (at: Hold) => {
  if (story.holds.includes(at)) readSync(openSync(join(T, 'holds', at), 'r'), Buffer.alloc(1))
}

const write = (frame: object) => process.stdout.write(`${JSON.stringify(frame)}\n`)

/** One block of the model's output: its start on the stream, then its whole `assistant` frame. */
function block(content: object) {
  const id = randomUUID()
  write({ type: 'stream_event', event: { type: 'message_start', message: { id } } })
  write({ type: 'stream_event', event: { type: 'content_block_start', index: 0, content_block: content } })
  write({ type: 'assistant', message: { id, role: 'assistant', content: [content] } })
  write({ type: 'stream_event', event: { type: 'content_block_stop', index: 0 } })
}

/** Says that its Bash tool is to run `command`; the call's id. */
function call(command: string): string {
  const id = `toolu_${randomUUID()}`
  block({ type: 'tool_use', id, name: 'Bash', input: { command } })
  return id
}

/** Runs `command` as its Bash tool would, reports its result to the call, and gives what it printed. */
function run(command: string, id = call(command)): string {
  const done = spawnSync('/bin/sh', ['-c', command], { encoding: 'utf8' })
  const content = `${done.stdout}${done.stderr}`
  appendFileSync(join(T, 'claude.log'), `$ ${command}\n${content}`)
  const failed = done.status !== 0
  write({ type: 'user', message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: id, content, is_error: failed }] } })
  if (failed) throw new Error(`${command}\n${content}`)
  return done.stdout.trim()
}

/** Asks the user for `command` as its Bash tool does, and runs it once it is allowed. */
async function ask(command: string): Promise<string> {
  const [id, tool, asked] = [randomUUID(), call(command), { command }]
  write({ type: 'control_request', request_id: id, request: { subtype: 'can_use_tool', tool_name: 'Bash', input: asked, tool_use_id: tool, decision_reason_type: 'rule', decision_reason_rule_source: 'projectSettings' } })
  const answer = JSON.parse((await input.next()).value!).response
  if (answer.request_id !== id || answer.response.behavior !== 'allow') throw new Error(`not allowed: ${JSON.stringify(answer)}`)
  return run(command, tool)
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
type Rules = (p: Prompt) => string | undefined | Promise<string | undefined>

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
    run(`workriver intent done ${intent} --text '${story.drill ? intent : story.title} merged.'`)
    run(`workriver chat post --project ${project} --to human --text '${story.drill ? intent : 'i1'} is done: ${story.done}'`)
    return 'M2'
  }
}

const teamlead: Rules = async ({ head, text, brief }) => {
  const intent = read(brief, /the teamlead of intent (\S+)/)
  const named = `"${story.repository}" {2}base "`
  const base = read(brief, new RegExp(`${named}([^"]+)"`))
  const name = story.name ?? read(brief, /the teamlead of intent \S+ "([^"]+)"/).toLowerCase()
  const tree = `${read(brief, new RegExp(`${named}[^"]+" {2}worktrees "([^"]+)"`))}/${name}`
  const branch = `feat/${name}`
  if (story.drill && text === 'Finish.') {
    run(`workriver team finish ${intent} --text 'Merged and checked.'`)
    return 'finished'
  }
  if (story.drill && text.startsWith('Time ')) {
    run(`workriver chat post --intent ${intent} --to human --text 'Reply ${Number(text.slice(5))}'`)
    return 'timed'
  }
  if (story.drill && (text === 'Link' || text === 'Data')) {
    run(`touch ${T}/${text}.ready; until test -e ${T}/${text}.go; do sleep .2; done`)
    run('workriver brief; test $? = 5')
    for (const n of text === 'Link' ? [1, 2] : [1]) {
      run(`workriver chat post --intent ${intent} --to human --text '${text} kept ${n}'; test $? = 4`)
    }
    if (text === 'Link') for (let i = 0; i < 216_000; i++) {
      block({ type: 'text', text: 'waiting ' + i + 'x'.repeat(1024) })
      if (process.stdout.writableNeedDrain) await once(process.stdout, 'drain')
    }
    block({ type: 'text', text: `offline ${text}` })
    run(`touch ${T}/${text}.sent`)
    return text
  }
  if (text === 'This intent is delegated to you.') {
    hold('L1')
    const repository = read(brief, new RegExp(`(\\S+) ${named}`))
    if (story.remote) run(`${GIT} clone -q ${story.remote} ${base}`)
    run(`${GIT} -C ${base} worktree add ${tree} -b ${branch} main`)
    if (story.drill === 'B') {
      run(`cd ${tree} && dd if=/dev/urandom of=payload bs=1M count=1024 && git add payload && ${GIT} commit -qm payload && git rm payload && ${GIT} commit -qm remove`)
    }
    const line = read(run(`workriver line add ${intent} --title '${story.title}' --repository ${repository} --branch ${branch} --base main --worktree ${tree}`), /^line (\S+) open/)
    const task = read(run(`workriver task add ${intent} --kind implement --title '${story.task}' --line ${line} --text '${story.text}'`), /^task (\S+)/)
    run(`workriver task add ${intent} --kind gate --gate test --title '${story.gate}' --line ${line} --after ${task} --text '${story.look}'`)
    const worker = read(run(`workriver agent start ${intent} w-impl --harness claude --dir ${tree}`), /^agent (\S+)/)
    run(`workriver task assign ${task} ${worker}`)
    return 'L1'
  }
  const worker = /from agent (\S+) \(worker\)/.exec(head)?.[1]
  if (worker !== undefined) {
    const generation = read(run(`workriver agent show ${worker}`), /generation (\d+)/)
    const start = performance.now()
    run(`workriver agent close ${worker} --generation ${generation}`)
    if (story.drill) {
      run(`timeout 60 tail --pid=$(cat ${T}/worker.pid) -s .02 -f /dev/null`)
      appendFileSync(join(T, 'claude.log'), 'close request to worker exit ' + Math.round(performance.now() - start) + ' ms\n')
    }
    return 'L2'
  }
  /** Asks the user whether the branch is to be merged as it is now: by its whole commit. */
  const askToMerge = (line: string) =>
    run(`workriver task add ${intent} --kind gate --gate merge --title '${story.task}' --line ${line} --commit ${run(`${GIT} -C ${tree} rev-parse HEAD`)} --text '${story.done}'`)
  const about = head.includes('from workriver ') && /about task (\S+) /.exec(head)?.[1]
  const answered = about ? run(`workriver task show ${about}`) : ''
  if (answered.startsWith(`task ${about} answered done gate `)) {
    const line = read(answered, / line (\S+) /)
    const sha = /^Asks about commit: "(\w+)"$/m.exec(answered)?.[1]
    if (sha === undefined) {
      hold('L3')
      if (story.question) {
        const options = story.question.options.map(o => ` --option '${o}'`).join('')
        run(`workriver chat post --intent ${intent} --ask '${story.question.ask}'${options}`)
      } else askToMerge(line)
      return 'L3'
    }
    // Asked again about a merge that failed: its line is closed already.
    if (brief.includes(`line ${line} open `)) run(`workriver line close ${line} --text '${story.done}'`)
    run(`workriver merge request ${line} --branch ${branch} --sha ${sha}`)
    return 'L4'
  }
  const q = story.question
  if (q && head.includes('from the user') && text === `> ${q.ask}\n\n${q.answer}`) {
    hold('L3a')
    askToMerge(read(brief, /line (\S+) open /))
    return 'L3a'
  }
  if (/from agent \S+ \(manager\)/.test(head) && text === 'merge now') {
    const [, request, line, sha] = /(\S+) intent \S+ repository \S+ line (\S+) "[^"]+" sha "(\w+)" requested(?! result)/.exec(brief) ?? []
    if (request === undefined) throw new Error(`no merge request is requested in:\n${brief}`)
    if (story.drill) run(`git -C ${base} fetch origin main`)
    run(`${GIT} -C ${base} merge --ff-only ${sha}`)
    if (story.drill && !run(`test -f ${T}/retry && echo retry || true`)) {
      run(`touch ${T}/merged; until test -e ${T}/push; do sleep .2; done`)
      if (story.drill === 'C') {
        const refusal = run(`cd ${base} && { git push --porcelain origin main || test $? = 1; }`)
        if (!/\[rejected\].*(fetch first|non-fast-forward)/.test(refusal)) throw Error(refusal)
        run(`workriver merge failed ${request} --text 'Non-fast-forward'`)
        run(`cd ${tree} && git fetch origin main && { ${GIT} merge origin/main || test -n "$(git ls-files -u notes.txt)"; }`)
        run(`cd ${tree} && printf 'one\\ntwo\\nthree\\n' > notes.txt && git add notes.txt && ${GIT} commit -qm resolve && test "$(cat notes.txt)" = "$(printf 'one\\ntwo\\nthree')"`)
        run(`touch ${T}/retry`)
        askToMerge(line!)
        return 'asked again'
      }
    }
    if (story.remote) run(`${GIT} -C ${base} push -q origin main`)
    run(`workriver merge done ${request} --sha ${sha} --how fast_forward`)
    run(`${GIT} -C ${base} worktree remove ${tree}`)
    if (!story.drill) run(`workriver team finish ${intent} --text '${story.done} Merged by fast-forward.'`)
    return 'L5'
  }
}

/** The worker of a team the user leads by word: its task's commits, one a word, each with its trailer. */
const led: Rules = ({ head, text, brief }) => {
  const task = read(brief, /task (\S+) (?:todo|doing) implement /)
  const commit = (change: string, subject: string) => {
    const name = read(run(`workriver task show ${task}`), /: Task: (\S+)$/m)
    if (head.includes('from the user')) hold('W2')
    run(change)
    run(`${GIT} commit -m '${subject}' -m 'Task: ${name}'`)
  }
  if (text.split('\n', 1)[0] === 'Assigned to you.') {
    run(`workriver task start ${task}`)
    commit(story.change, story.task)
    return 'W1'
  }
  const file = /^Add (\S+)\.$/.exec(text)?.[1]
  if (file !== undefined) {
    commit(`echo ${file} > ${file} && git add ${file}`, `Add ${file}`)
    return 'W2'
  }
  if (text === 'Deliver it.') {
    if (story.drill) run(`echo ${process.pid} >${T}/worker.pid`)
    run(`workriver task evidence ${task} --command '${story.check}' --result '${run(story.check)}' --passed`)
    run(`workriver task deliver ${task} --text '${story.delivered}'`)
    return 'W3'
  }
}

const worker: Rules = async p => {
  if (story.led) return led(p)
  const { head, text } = p
  const task = /about task (\S+)/.exec(head)?.[1]
  if (task !== undefined && text.split('\n', 1)[0] === 'Assigned to you.') {
    run(`workriver task start ${task}`)
    run(story.change)
    run(`${GIT} commit -a -m '${story.task}'`)
    const result = await (story.asks ? ask : run)(story.check)
    run(`workriver task evidence ${task} --command '${story.check}' --result '${result}' --passed`)
    run(`workriver task deliver ${task} --text '${story.delivered}'`)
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
async function turn(uuid: string, content: string) {
  write({ type: 'command_lifecycle', state: 'started', command_uuid: uuid })
  process.chdir(DIR)
  // Leave the in-progress mark visible before the first output.
  if (story.drill && content.includes('\nTime ')) spawnSync('sleep', ['1'])
  const brief = run('workriver brief')
  const rules = ROLES.find(([words]) => role(brief).includes(words))?.[1]
  if (rules === undefined) throw new Error(`no role in: ${role(brief)}`)
  const [head = '', ...rest] = content.split('\n')
  const said = (await rules({ head, text: rest.join('\n').trim(), brief })) ?? 'no rule'
  block({ type: 'text', text: said })
  write({ type: 'result', subtype: 'success', is_error: false, result: said, usage: { input_tokens: 0, output_tokens: 0 } })
}

for (let next = await input.next(); !next.done; next = await input.next()) {
  const line = next.value
  const frame = JSON.parse(line)
  if (frame.type === 'control_request' && frame.request.subtype === 'initialize') {
    // Before "up" no turn is open: this `brief` is reported nowhere.
    if (role(execFileSync('workriver', ['brief'], { encoding: 'utf8' })).includes(', the teamlead of ')) hold('teamlead')
    const response = { claude_code_version: VERSION, models: [{ value: 'default', displayName: 'Default', description: '' }] }
    write({ type: 'control_response', response: { subtype: 'success', request_id: frame.request_id, response } })
  } else if (frame.type === 'user') {
    await turn(frame.uuid, frame.message.content)
  } else {
    throw new Error(`a frame the case has no answer for: ${line}`)
  }
}

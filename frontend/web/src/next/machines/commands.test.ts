// The commands the page gives (services.md 10), pasted into a real sh. The package has the real
// installer; ssh, systemd and the program are stand-ins, and everything is in a folder of the test's own.
import { execFileSync } from 'node:child_process'
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readlinkSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import type { UserMachine } from '../api/calls'
import type { Package } from '../api/wire'
import { joinCommand, sshName, upgradeCommand } from './Machines'

const SSH = 'me@always-on.example'
const far: UserMachine = { id: 'far', name: 'far', state: 'active', version: '0.1.0', connected: true, ever_connected: true, heard_at_ms: null, harnesses: [], sign_in: [], ssh: SSH }

let root: string, home: string
const program = (at: string, lines: string) => {
  mkdirSync(dirname(at), { recursive: true })
  writeFileSync(at, `#!/bin/sh\n${lines}\n`)
  chmodSync(at, 0o700)
}
const words = (file: string) => readFileSync(join(root, file), 'utf8').split('\0').slice(0, -1)
const paste = (command: string) =>
  execFileSync('/bin/sh', ['-c', command], { env: { HOME: home, PATH: `${root}/stand-ins:/usr/bin:/bin` }, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] })

/** The always-on machine's folder of the packages, with this version in it. */
const packaged = (version: string): Package => {
  const dir = join(root, 'there/workriver')
  for (const build of ['linux-x86_64', 'linux-arm64', 'macos-arm64'])
    program(join(dir, version, build, 'workriver'), `[ "$1" != init ] || { printf '%s\\0' "$@" > '${root}/init'; mkdir -p "$3"; echo '{"ssh": ""}' > "$3/workriver.json"; }`)
  copyFileSync(join(import.meta.dirname, '../../../../../packaging/install.sh'), join(dir, version, 'install.sh'))
  chmodSync(join(dir, version, 'install.sh'), 0o700)
  return { dir, version }
}

beforeEach(() => {
  root = realpathSync(mkdtempSync(join(tmpdir(), 'workriver-commands-')))
  home = join(root, 'home')
  mkdirSync(home)
  // What ssh is given first; then, as a login there does, its last word in a shell.
  program(join(root, 'stand-ins/ssh'), `[ -e '${root}/ssh' ] || printf '%s\\0' "$@" > '${root}/ssh'\nfor last; do :; done\nexec /bin/sh -c "$last"`)
  program(join(root, 'stand-ins/systemctl'), 'exit 1')
})
afterEach(() => rmSync(root, { recursive: true }))

describe('the command that joins', () => {
  it('brings the package over ssh and gives install.sh each value as one word, whatever the path', () => {
    const socket = `/it's "$HOME" \`x\` \\n!/api.sock`
    const pack = packaged('0.1.0')
    paste(joinCommand('far', socket, pack, SSH))
    expect(words('ssh')).toEqual([SSH, `tar cz -C ${pack.dir} 0.1.0`])
    const given = words('init')
    expect(given.slice(0, -1)).toEqual(['init', '--data', `${home}/workriver-data`, '--ssh', SSH, '--join'])
    expect(JSON.parse(given.at(-1)!)).toEqual({ machine_id: 'far', socket })
    expect(statSync(join(home, 'workriver')).mode & 0o777).toBe(0o700)
    expect(readlinkSync(join(home, 'workriver/bin'))).toMatch(`${home}/workriver/0.1.0/`)
  })

  it('is the one without a package in development, and never holds a name ssh would not take', () => {
    const own = `--join '{"machine_id":"far","socket":"/api.sock"}'`
    expect(joinCommand('far', '/api.sock', undefined, SSH)).toBe(`workriver init --data ~/workriver-data --ssh ${SSH} ${own}`)
    for (const bad of [undefined, '', '-oProxyCommand=x', 'a;b']) expect(joinCommand('far', '/api.sock', undefined, bad)).toBe(`workriver init --data ~/workriver-data --ssh always-on ${own}`)
  })

  it('takes the names install.sh and the service take', () => {
    for (const good of ['always-on', 'me@always-on.example', '10.0.0.7', '_a', 'a@b@c']) expect(sshName(good), good).toBe(true)
    for (const bad of ['', '-oProxyCommand=x', '-p', 'user@-oProxyCommand=x', '@host', 'user@', 'a b', 'a;b', '$(x)', '`x`', 'a/b', 'a:22', 'a\nb', 'a\n', "a'b", '%h', 'höst'])
      expect(sshName(bad), bad).toBe(false)
  })
})

describe('the command that upgrades', () => {
  it('brings the new version over ssh and leaves the settings as they are', () => {
    paste(joinCommand('far', '/api.sock', packaged('0.1.0'), SSH))
    for (const file of ['ssh', 'init']) rmSync(join(root, file))
    const pack = packaged('0.2.0')
    paste(upgradeCommand(far, false, pack)!)
    expect(words('ssh')).toEqual([SSH, `tar cz -C ${pack.dir} 0.2.0`])
    expect(existsSync(join(root, 'init'))).toBe(false)
    expect(readlinkSync(join(home, 'workriver/bin'))).toMatch(`${home}/workriver/0.2.0/`)
  })

  it('names the data where that machine has it: no second workriver is made in the default folder', () => {
    const data = join(root, 'other-data')
    paste(`${joinCommand('far', '/api.sock', packaged('0.1.0'), SSH)} --data ${data}`)
    const settings = readFileSync(join(data, 'workriver.json'))
    rmSync(join(root, 'init'))
    const said = paste(upgradeCommand({ ...far, data }, false, packaged('0.2.0'))!)
    expect([existsSync(join(root, 'init')), existsSync(join(home, 'workriver-data'))]).toEqual([false, false])
    expect(readFileSync(join(data, 'workriver.json'))).toEqual(settings)
    expect(said).toContain(`${home}/workriver/bin/workriver machine --data ${data}\n`)
    expect(said).not.toContain('serve')
  })

  it('is this version already here for the machine of the data service', () => {
    const pack = { dir: '/home/me/workriver', version: '0.2.0' }
    expect(upgradeCommand({ ...far, ssh: undefined, data: '/srv/data' }, true, pack)).toBe('/home/me/workriver/0.2.0/install.sh --data /srv/data')
  })

  it('is not given at the same version, in development, or without a name ssh and a folder install.sh would take', () => {
    const pack = { dir: '/home/me/workriver', version: '0.2.0' }
    for (const data of [null, '', 'relative', '/a b', '/a;b', '/$(b)', "/a'b", '/a\nb', '/a\n', '/ä'])
      for (const here of [false, true]) expect(upgradeCommand({ ...far, data }, here, pack), String(data)).toBeUndefined()
    expect(upgradeCommand({ ...far, version: '0.2.0' }, false, pack)).toBeUndefined()
    expect(upgradeCommand({ ...far, version: '0.2.0' }, true, pack)).toBeUndefined()
    expect(upgradeCommand({ ...far, version: null }, false, pack)).toBeUndefined()
    expect(upgradeCommand({ ...far, state: 'removed' }, false, pack)).toBeUndefined()
    expect(upgradeCommand(far, false, undefined)).toBeUndefined()
    for (const ssh of [undefined, '-oProxyCommand=x', 'a;b', 'a b']) expect(upgradeCommand({ ...far, ssh }, false, pack)).toBeUndefined()
  })
})

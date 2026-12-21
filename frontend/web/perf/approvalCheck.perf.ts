import { expect, test } from '@playwright/test'
import { check, type Sample } from './approvalCheck'

const sample: Sample = {
  view: { card: 'card', first: 1050, ready: 1570 },
  row: { card: 'card', id: 'ask', request: 51, generation: 3 },
  request: { approval: 'ask', seq: 51, generation: 3 },
  agent: 'lead', heads: { lead: 50, other: 30 },
  commands: [{ seq: 1, recorded: 'letter' }], expected: [{ seq: 1, recorded: 'letter' }],
}
const log = `980 opening
990 opening-sent
995 bound local
998 confirmed
1000 connected
1020 message card
1060 released
1062 chose-command
1062 command 1
1070 copy other 30
1100 copy lead 50
1120 data-committed 1 0
1130 data-end 1 200
1140 saved 1
1350 copy lead 52`.split('\n').map(s => s.split(' '))

test('paint to usable excludes setup and the end of copying', () => {
  expect(check(sample, log).seconds).toBe(0.52)
})
test('reject a different request on the same card', () => {
  expect(() => check({ ...sample, request: { ...sample.request, approval: 'other' } }, log)).toThrow('request')
})
test('reject missing history even when the card works', () => {
  expect(() => check(sample, log.filter(e => e[2] !== 'other'))).toThrow('other')
})
test('reject a refusal counted as a successful command', () => {
  expect(() => check({ ...sample, commands: [{ seq: 1, refused: 'denied' }] }, log)).toThrow('outcome')
})
test('measure both origins, keep piece commits with the same through value', () => {
  const extra = [...log]
  extra.splice(-1, 0, ['1260', 'copy', 'lead', '50'])
  expect(check(sample, extra)).toMatchObject({
    ahead: 2, agents: 2, fromOpeningSentMs: { first: 60, ready: 580 }, fromConnectedMs: { first: 50, ready: 570 },
  })
})

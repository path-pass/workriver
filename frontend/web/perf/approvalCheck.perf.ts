import { expect, test } from '@playwright/test'
import { card } from './copyTrace'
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
test('measure all three origins, keep piece commits with the same through value', () => {
  const extra = [...log]
  extra.splice(-1, 0, ['1260', 'copy', 'lead', '50'])
  expect(check(sample, extra)).toMatchObject({
    ahead: 2, agents: 2, fromOpeningSentMs: { first: 60, ready: 580 }, fromConnectedMs: { first: 50, ready: 570 },
    fromReleaseMs: { first: -10, copied: 290, stored: 80, ready: 510 },
  })
})
test('count turns through request copy in log order, including a whole Compare as one', () => {
  const extra = [...log]
  extra.splice(-1, 0, ['1200', 'chose-page'], ['1201', 'copy', 'lead', '50'],
    ['1202', 'chose-page'], ['1300', 'chose-compare', '24'], ['1350', 'chose-page'])
  extra.push(['1350', 'chose-page'])
  expect(check(sample, extra).choices).toEqual({
    command: { count: 1, longest: 1 }, page: { count: 3, longest: 2 }, compare: { count: 1, longest: 1 },
  })
})
test('no backlog uses the card commit as release', () => {
  expect(check({ ...sample, heads: {} }, log.filter(e => e[1] !== 'released')).fromReleaseMs)
    .toMatchObject({ card: 0, first: 30, copied: 330, ready: 550 })
})
test('do not count a file before its change was copied', () => {
  expect(() => check({ ...sample, change: 53 }, log)).toThrow('change')
})
test('a card visible after release is valid outside calibration', () => {
  expect(check({ ...sample, view: { ...sample.view, first: 1100 } }, log).seconds).toBe(0.47)
})
test('include the end of supply and final reply independently', () => {
  expect(check({ ...sample, supply: { end: 1500, count: 1 } }, log)).toMatchObject({
    supply: { beforeEnd: false }, fromOpeningSentMs: { supplyEnd: 510, stored: 150 },
  })
})
test('same millisecond before the card does not count as a page ahead', () => {
  const extra = [...log]
  extra.splice(5, 0, ['1020', 'copy', 'lead', '1'])
  expect(check({ ...sample, heads: {} }, extra).ahead).toBe(1)
})
test('reject a reply recorded before the command commit', () => {
  const extra = [...log]
  extra.splice(9, 0, ...extra.splice(-2, 1))
  expect(() => check(sample, extra)).toThrow('early answer')
})

test('a failed read invalidates the card even if the old controls remain', async ({ page }) => {
  const seen = card(page, 'tool')
  await page.evaluate(() => {
    document.body.innerHTML = `<article data-message="new"><div data-card="approval"><div data-ask="tool"></div>
      <p data-failed>request read failed</p><span data-tool></span>
      <div data-options><button data-option="accept">Accept</button></div></div></article>`
  })
  await expect(seen).rejects.toThrow('request read failed')
})

test('keep the viewport and frame observations separate from the centre time', () => {
  const view = { ...sample.view, inView: 1005, frameMs: 16.7 }
  expect(check({ ...sample, view }, log)).toMatchObject({ seconds: 0.52, toCentreMs: 45, frameMs: 16.7 })
})

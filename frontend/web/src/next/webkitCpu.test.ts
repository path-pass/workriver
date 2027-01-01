import { execFileSync } from 'node:child_process'
import { describe, expect, it, vi } from 'vitest'
import { idleShare, webkitCpuSeconds } from '../../perf/measure'

describe('WebKit CPU time from ps', () => {
  it('refuses a sample with no Playwright WebKit process', () => {
    expect(() => webkitCpuSeconds('  17 0:01.25 /other/browser')).toThrow(/No Playwright WebKit process/)
  })

  it('accepts an idle WebKit process and records only matching processes', () => {
    expect(webkitCpuSeconds('  10 0:00 /pw-browsers/webkit/a')).toEqual(new Map([[10, 0]]))
    expect(webkitCpuSeconds('  10 1-01:02:03.5 /pw-browsers/webkit/a\n  11 0:01 /pw-browsers/webkit/b\n  12 0:30 /other')).toEqual(new Map([[10, 90123.5], [11, 1]]))
    // Only this run's browsers folder: another run's WebKit beside it is not counted.
    expect(webkitCpuSeconds('  10 0:02 /mine/pw/webkit-1/a\n  11 0:05 /theirs/pw-browsers/webkit-1/a', '/mine/pw/')).toEqual(new Map([[10, 2]]))
  })

  it('refuses unreadable CPU time in a matching row', () => {
    expect(() => webkitCpuSeconds('  10 unknown /pw-browsers/webkit/a')).toThrow(/Invalid WebKit CPU time/)
  })
})

vi.mock('node:child_process', async importOriginal => ({
  ...await importOriginal<typeof import('node:child_process')>(),
  execFileSync: vi.fn(),
}))

it('refuses an idle measurement when a sampled WebKit process disappears', async () => {
  // The processes of this run's browsers folder, whichever the environment names.
  vi.stubEnv('PLAYWRIGHT_BROWSERS_PATH', '/pw-browsers')
  vi.mocked(execFileSync)
    .mockReturnValueOnce('101 0:10 /pw-browsers/webkit/a\n102 0:00 /pw-browsers/webkit/b')
    .mockReturnValueOnce('102 0:02 /pw-browsers/webkit/b')
  const page = { waitForTimeout: async () => {} }
  await expect(idleShare(page)).rejects.toThrow(/101.*disappeared/)
  vi.unstubAllEnvs()
})

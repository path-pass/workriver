import { describe, expect, it } from 'vitest'
import { webkitCpuSeconds } from '../../perf/measure'

describe('WebKit CPU time from ps', () => {
  it('refuses a sample with no Playwright WebKit process', () => {
    expect(() => webkitCpuSeconds('  0:01.25 /other/browser')).toThrow(/No Playwright WebKit process/)
  })

  it('accepts an idle WebKit process and sums only matching processes', () => {
    expect(webkitCpuSeconds('  0:00 /pw-browsers/webkit/a')).toBe(0)
    expect(webkitCpuSeconds('  1-01:02:03.5 /pw-browsers/webkit/a\n  0:01 /pw-browsers/webkit/b\n  0:30 /other')).toBe(90124.5)
  })

  it('refuses unreadable CPU time in a matching row', () => {
    expect(() => webkitCpuSeconds('  unknown /pw-browsers/webkit/a')).toThrow(/Invalid WebKit CPU time/)
  })
})

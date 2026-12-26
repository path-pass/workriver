// Says a run of the page's tests in words: `node report.mjs report.json`, the JSON report of
// `playwright merge-reports`. The totals, each failed test, and each flaky one (it failed, and
// passed when run again) by name; a flaky one is a warning on the run's page too.
import { readFileSync } from 'node:fs'

const { suites, stats, errors } = JSON.parse(readFileSync(process.argv[2], 'utf8'))
const named = { unexpected: [], flaky: [] }
const walk = (suite, above) => {
  for (const spec of suite.specs ?? [])
    for (const t of spec.tests)
      named[t.status]?.push(`[${t.projectName}${spec.tags.map(tag => ` @${tag}`).join('')}] ${spec.file}:${spec.line} ${[...above, spec.title].join(' › ')}`)
  for (const s of suite.suites ?? []) walk(s, [...above, s.title])
}
for (const file of suites) walk(file, [])

console.log(`page tests: ${stats.expected} passed, ${stats.unexpected} failed, ${stats.flaky} flaky, ${stats.skipped} skipped`)
for (const e of errors) console.log(`- error: ${e.message}`)
for (const t of named.unexpected.sort()) console.log(`- failed: ${t}`)
for (const t of named.flaky.sort()) console.log(`- FLAKY, passed only when run again: ${t}`)

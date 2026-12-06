import { yearData, yearRequired } from './measure'

/** Fail the required run before starting a browser or daemon if its blocking tiers cannot be measured. */
export default function requiredData() {
  if (process.env.PERF_DIAGNOSTIC !== '1' && !yearData()) throw new Error(yearRequired)
}

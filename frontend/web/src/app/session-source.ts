// The present page's session (session/Session.tsx takes it from here): the service's cookie,
// or, with the sample (VITE_MOCK=1), signed in without asking.
import type { SessionSource } from '@/session/Session'
import { MOCK } from '@/workspace/source'
import { rememberWanted, startSession } from '@/api/session'
import { SIGNED_OUT } from '@/api/http'

export const presentSession: SessionSource = { start: startSession, known: MOCK, signedOut: SIGNED_OUT, remember: rememberWanted }

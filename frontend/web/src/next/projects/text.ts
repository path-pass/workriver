import type en from '@/i18n/next/projects/en'
import { useText } from '@/i18n/next'

/** The left column's texts (the `next.projects` namespace). */
export const useProjectsText = () => useText<typeof en>('projects')

import type { Import, ImportState } from '@/lib/api/schema.gen'

const AT_WORK: ReadonlySet<ImportState> = new Set(['scanning', 'running', 'undoing'])
const OVER: ReadonlySet<ImportState> = new Set(['done', 'cancelled', 'undone'])

/** Whether the server works on the import, so it changes by itself. */
export const isAtWork = ({ state }: Import) => AT_WORK.has(state)
export const isOver = ({ state }: Import) => OVER.has(state)

/** How many of the files found have their outcome. */
export function settled({ progress }: Import): number {
  const { created, extended, present, repeated, skipped, failed, undone } = progress
  return created + extended + present + repeated + skipped + failed + undone
}

/** A share in whole percent; everything of nothing is all of it. */
export const percent = (done: number, total: number) =>
  total === 0 ? 100 : Math.min(100, Math.floor((done / total) * 100))

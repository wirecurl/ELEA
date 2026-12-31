import { toast } from 'sonner'

import { INSUFFICIENT_STORAGE, isApiError } from '@/lib/api/client'
import { type CopiedItem, copiesUrl, copyUrl, deleteCopies } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { CopyProgress } from '@/lib/api/schema.gen'
import { awaitCopies, doneOf } from '@/lib/copies'
import { formatCount } from '@/lib/format'
import { save } from '@/lib/made-download'
import { missingOf } from '@/lib/missing-copies'
import { m } from '@/paraglide/messages'

import { CopiesProgress } from './copies-progress'
import { MissingNames } from './missing-copies'

/** Long enough to notice that the browser did not save the file. */
const DONE_MS = 15_000

const underWay = new Set<AbortController>()

const warn = (event: BeforeUnloadEvent) => event.preventDefault()

/** Gives up all copies that are being made, when the user signs out. */
export function stopCopies(): void {
  for (const controller of underWay) controller.abort()
}

/**
 * Shows how far the copies of `items` are, wherever in the app the user goes, and saves them once they are made: one
 * as it is, several as an archive. `full` says that they have the full size.
 */
export async function followCopies(id: string, items: readonly CopiedItem[], full: boolean): Promise<void> {
  const controller = new AbortController()
  underWay.add(controller)
  window.addEventListener('beforeunload', warn)
  const count = items.length
  const tell = (progress?: CopyProgress, message?: string | number) =>
    toast.loading(m.copies_making({ count }), {
      id: message,
      description: count > 1 && <CopiesProgress done={progress ? doneOf(progress) : 0} total={count} />,
      cancel: { label: m.ui_cancel(), onClick: () => controller.abort() },
    })
  const message = tell()
  try {
    const progress = await awaitCopies(id, controller.signal, (next) => tell(next, message))
    // Those that were made wait for a while, in case the browser does not get to the end of them.
    if (progress) handOver(id, items, progress)
    else deleteCopies(id).catch(() => undefined)
  } catch (error) {
    if (isApiError(error, 'unauthenticated')) return
    const isTooMuch = isApiError(error, 'copy_too_large') || isApiError(error, INSUFFICIENT_STORAGE)
    toast.error(errorMessage(error), { description: full && isTooMuch ? m.copies_smaller() : undefined })
  } finally {
    toast.dismiss(message)
    underWay.delete(controller)
    if (underWay.size === 0) window.removeEventListener('beforeunload', warn)
  }
}

function handOver(id: string, items: readonly CopiedItem[], progress: CopyProgress) {
  const { made, failed, failedVersions = [] } = progress
  const [first, ...others] = items.filter(({ assetId, version }) =>
    version === undefined ? !failed.includes(assetId) : !failedVersions.includes(version),
  )
  const missing = failed.length + failedVersions.length
  // Of the versions of one photo, all have its name.
  const description = failed.length > 0 && <MissingNames missing={missingOf(progress)} />
  if (first === undefined) {
    toast.error(m.copies_none({ count: items.length }), { description, duration: DONE_MS })
    return
  }
  const url = others.length === 0 ? copyUrl(id, first) : copiesUrl(id)
  const options = { duration: DONE_MS, action: { label: m.copies_again(), onClick: () => save(url) } }
  save(url)
  if (missing === 0) toast.success(m.copies_done({ count: made }), options)
  else toast.warning(m.copies_some({ count: missing, shown: formatCount(missing) }), { ...options, description })
}

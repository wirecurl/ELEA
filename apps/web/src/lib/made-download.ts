import type { MouseEvent } from 'react'
import { toast } from 'sonner'

import { isApiError, probe } from '@/lib/api/client'
import type { AssetKind } from '@/lib/api/schema.gen'
import type { ActionEntry, DownloadEntry } from '@/lib/entries'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** How long until the next question; what takes long is asked for less often. */
const FIRST_WAIT_MS = 500
const LONGEST_WAIT_MS = 5_000

/** Saves what is at `url`; a link with `download` leaves the page alone, also when the server answers with an error. */
export function save(url: string) {
  const link = document.createElement('a')
  link.href = url
  link.download = ''
  link.click()
}

/**
 * Asks until the server has made what a download needs, for which `ask` answers nothing before. Meanwhile a message
 * says so and lets the user cancel it, after which nothing comes either.
 */
export async function onceMade<T>(ask: (signal: AbortSignal) => Promise<T | undefined>): Promise<T | undefined> {
  const controller = new AbortController()
  const { signal } = controller
  let message: string | number | undefined
  try {
    for (let wait = FIRST_WAIT_MS; ; wait = Math.min(LONGEST_WAIT_MS, wait * 1.5)) {
      const made = await ask(signal)
      if (made !== undefined || signal.aborted) return signal.aborted ? undefined : made
      message ??= toast.loading(m.download_preparing(), {
        cancel: { label: m.ui_cancel(), onClick: () => controller.abort() },
      })
      await new Promise((resolve) => setTimeout(resolve, wait))
      if (signal.aborted) return undefined
    }
  } catch (error) {
    if (signal.aborted) return undefined
    throw error
  } finally {
    if (message !== undefined) toast.dismiss(message)
  }
}

const underWay = new Set<string>()

/** Saves a file the server may have to make first, as with the part of a trimmed video. */
export async function saveOnceMade(url: string): Promise<void> {
  if (underWay.has(url)) return
  underWay.add(url)
  try {
    const isMade = await onceMade(async (signal) => {
      try {
        await probe(url, signal)
        return true
      } catch (error) {
        // With too many others under way, the server does not begin with this one yet.
        if (isApiError(error, 'not_ready') || isApiError(error, 'too_many_files')) return undefined
        throw error
      }
    })
    if (isMade) save(url)
  } catch (error) {
    toastError(error)
  } finally {
    underWay.delete(url)
  }
}

/** What a download of the file an asset shows does in a menu: that of a video may be the part of a trimmed one. */
export const savingOf = (kind: AssetKind, url: string): Pick<ActionEntry, 'run'> | Pick<DownloadEntry, 'href'> =>
  kind === 'video' ? { run: () => void saveOnceMade(url) } : { href: url }

/** What a click on a link to a file does that the server may have to make first. */
export const savingClick = (url: string) => (event: MouseEvent) => {
  event.preventDefault()
  void saveOnceMade(url)
}

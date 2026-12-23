import { useMutation, useQueryClient } from '@tanstack/react-query'
import { BanIcon, CheckIcon, RotateCcwIcon, Trash2Icon } from 'lucide-react'
import { type ReactNode, useState } from 'react'
import { toast } from 'sonner'

import { ConfirmDialog } from '@/components/confirm-dialog'
import { acceptGuestFiles, deleteGuestFiles, refuseGuestFiles, restoreGuestFiles } from '@/lib/api/endpoints'
import type { GuestFileFilter } from '@/lib/api/schema.gen'
import type { ActionEntry } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import { albumsOf, dropFromList, type SentFile } from '@/lib/guests/owner'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** The most files the server decides about at once. */
const AT_ONCE = 500

export const DECISION_KEYS = { accept: 'A', refuse: 'Delete' }

/** What to do once files are decided about, such as to go on to the next. */
type Done = () => void | Promise<void>

async function inBatches(ids: readonly string[], send: (ids: string[]) => Promise<unknown>) {
  for (let start = 0; start < ids.length; start += AT_ONCE) await send(ids.slice(start, start + AT_ONCE))
}

/** Taking in, refusing, taking back and deleting what guests sent. */
export function useGuestDecision(show: GuestFileFilter) {
  const queryClient = useQueryClient()
  // Kept after closing, so the dialog's text stays while it fades out.
  const [asked, setAsked] = useState<{ files: readonly SentFile[]; done: Done }>()
  const [asking, setAsking] = useState(false)
  const decide = useMutation({
    mutationFn: ({ files, send }: Decision) =>
      inBatches(
        files.map((file) => file.id),
        send,
      ),
    onSuccess: async (_, { files, done, message }) => {
      await done()
      dropFromList(queryClient, show, new Set(files.map((file) => file.id)))
      message()
    },
    onError: toastError,
    onSettled: (_result, _error, { changes }) =>
      Promise.all(['guests', 'notices', ...changes].map((key) => queryClient.invalidateQueries({ queryKey: [key] }))),
  })

  const run = (decision: Decision) => {
    // A key held down must not decide twice about the same file.
    if (!decide.isPending) decide.mutate(decision)
  }
  const undoRefusal = async (ids: readonly string[]) => {
    try {
      await inBatches(ids, restoreGuestFiles)
    } catch (error) {
      toastError(error)
    }
    await queryClient.invalidateQueries({ queryKey: ['guests'] })
  }

  const accept = (files: readonly SentFile[], done: Done) => {
    const count = files.length
    const album = albumsOf(files)
    run({
      files,
      done,
      send: acceptGuestFiles,
      changes: ['timeline', 'albums', 'assets', 'trash', 'duplicates'],
      message: () => {
        const text = { count, shown: formatCount(count), album }
        toast.success(album === '' ? m.guests_accepted_library(text) : m.guests_accepted(text))
      },
    })
  }
  const refuse = (files: readonly SentFile[], done: Done) =>
    run({
      files,
      done,
      send: refuseGuestFiles,
      changes: [],
      message: () =>
        toast.success(m.guests_refused({ count: files.length, shown: formatCount(files.length) }), {
          action: { label: m.action_undo(), onClick: () => void undoRefusal(files.map((file) => file.id)) },
        }),
    })
  const restore = (files: readonly SentFile[], done: Done) =>
    run({
      files,
      done,
      send: restoreGuestFiles,
      changes: [],
      message: () => toast.success(m.guests_restored({ count: files.length, shown: formatCount(files.length) })),
    })

  /** What can be done with files of the list; `done` runs once they are off it. */
  const entries = (files: readonly SentFile[], done: Done): ActionEntry[] => {
    if (show === 'refused') {
      return [
        { key: 'restore', label: m.guests_restore(), icon: RotateCcwIcon, run: () => restore(files, done) },
        {
          key: 'delete',
          label: m.menu_delete_permanently(),
          icon: Trash2Icon,
          destructive: true,
          run: () => {
            setAsked({ files, done })
            setAsking(true)
          },
        },
      ]
    }
    const ready = files.filter((file) => file.state === 'ready')
    return [
      {
        key: 'accept',
        label: m.guests_accept(),
        icon: CheckIcon,
        shortcut: DECISION_KEYS.accept,
        blocked:
          ready.length > 0
            ? undefined
            : files.some((file) => file.state === 'checking')
              ? m.guests_accept_checking()
              : m.guests_accept_unreadable(),
        // The others stay where they are.
        run: () => accept(ready, done),
      },
      {
        key: 'refuse',
        label: m.guests_refuse(),
        icon: BanIcon,
        shortcut: DECISION_KEYS.refuse,
        run: () => refuse(files, done),
      },
    ]
  }

  const count = asked?.files.length ?? 0
  const dialog: ReactNode = (
    <ConfirmDialog
      open={asking}
      onOpenChange={setAsking}
      pending={decide.isPending}
      confirmation={{
        title: m.guests_delete_title({ count, shown: formatCount(count) }),
        description: m.guests_delete_description(),
        confirm: m.menu_delete_permanently(),
        destructive: true,
      }}
      onConfirm={() =>
        asked &&
        run({
          files: asked.files,
          done: () => {
            setAsking(false)
            return asked.done()
          },
          send: deleteGuestFiles,
          changes: [],
          message: () => toast.success(m.guests_deleted({ count, shown: formatCount(count) })),
        })
      }
    />
  )
  return { entries, dialog }
}

interface Decision {
  files: readonly SentFile[]
  /** Runs, and ends, before the files leave the list. */
  done: Done
  send: (ids: string[]) => Promise<unknown>
  /** The lists beside the guests' that change with it. */
  changes: readonly string[]
  message: () => void
}

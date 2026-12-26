import { useQuery } from '@tanstack/react-query'
import { CopyIcon, ScanQrCodeIcon, ScanTextIcon } from 'lucide-react'
import { type KeyboardEvent, useRef, useState } from 'react'
import { toast } from 'sonner'

import { ActionButton } from '@/components/selection/action-button'
import { assetCodesQuery, assetTextQuery } from '@/lib/api/endpoints'
import type { Asset } from '@/lib/api/schema.gen'
import type { ActionEntry } from '@/lib/entries'
import { wholeText } from '@/lib/photo-text'
import { isShortcut } from '@/lib/shortcuts'
import { m } from '@/paraglide/messages'

import { CodeDialog } from './code-dialog'
import type { ShownPhoto } from './face-tags'
import { PhotoText } from './photo-text'
import { untouchedResource } from './resource'
import { selectAll } from './text-selection'

export const TEXT_KEY = 'W'
const ALL = 'Control+A'

/**
 * The text and the QR codes in the photo of the viewer: shown on it once asked for, until the viewer closes. After a
 * search for `find`, the words found are marked until it is asked for or put away. `still` is off while something else
 * is over the photo, and `compared` while the photo shows as it was taken: without its edit, the text is elsewhere and
 * may be more.
 */
export function useTextTools(
  asset: Asset | undefined,
  { still, compared, find }: { still: boolean; compared: boolean; find: string | undefined },
) {
  const [asked, setAsked] = useState<boolean>()
  const layer = useRef<HTMLDivElement>(null)
  const photo = asset?.kind === 'image' ? asset : undefined
  // Edited on a phone, it was taken in another file, in which nobody read the text.
  const unread = compared && photo !== undefined && untouchedResource(photo) !== undefined
  const legible = still && !unread
  const { data } = useQuery({
    ...assetTextQuery(photo?.id ?? '', {
      find,
      original: compared && !unread,
      picture: photo?.edit?.rendering?.geometryId ?? undefined,
    }),
    enabled: photo !== undefined,
  })
  const { data: found } = useQuery({
    ...assetCodesQuery(photo?.id ?? '', {
      original: compared && !unread,
      picture: photo?.edit?.rendering?.geometryId ?? undefined,
    }),
    enabled: photo?.traits.qrCode === true,
  })
  const [opened, setOpened] = useState<{ text: string; open: boolean }>()
  const lines = data?.lines ?? []
  const codes = found?.codes ?? []
  const there = lines.length > 0 || codes.length > 0
  const on = asked === true && there
  const toggle = () => setAsked(!on)
  const [icon, name, show, hide] =
    lines.length === 0
      ? [ScanQrCodeIcon, m.viewer_code, m.viewer_code_show, m.viewer_code_hide]
      : codes.length === 0
        ? [ScanTextIcon, m.viewer_text, m.viewer_text_show, m.viewer_text_hide]
        : [ScanTextIcon, m.viewer_text_and_code, m.viewer_text_and_code_show, m.viewer_text_and_code_hide]

  const copyAll = async () => {
    try {
      // Without HTTPS, browsers give no access to the clipboard.
      await navigator.clipboard.writeText(wholeText(lines))
      toast.success(m.viewer_text_copied())
    } catch {
      if (layer.current) selectAll(layer.current)
      toast.error(m.viewer_text_copy_failed())
    }
  }

  return {
    /** What goes over the photo and moves with it. */
    marks:
      there && legible && asked !== false && (on || lines.some(({ words }) => words.some(({ found }) => found)))
        ? (shown: ShownPhoto) => (
            <PhotoText
              lines={lines}
              codes={codes}
              onCode={({ text }) => setOpened({ text, open: true })}
              shown={shown}
              readable={on}
              layer={layer}
            />
          )
        : undefined,
    /** Shows and hides it, for the menus. */
    entries: (there
      ? [{ key: 'text', label: on ? hide() : show(), icon, shortcut: TEXT_KEY, run: toggle }]
      : []) satisfies ActionEntry[],
    button: (className: string) =>
      there && (
        <ActionButton
          label={name()}
          shortcut={TEXT_KEY}
          icon={icon}
          pressed={on}
          className={className}
          onClick={toggle}
        />
      ),
    /** What can be done with the text while it shows, beside the bar. */
    tools: (on && legible && lines.length > 0
      ? [{ key: 'copy-text', label: m.viewer_text_copy(), icon: CopyIcon, run: () => void copyAll() }]
      : []) satisfies ActionEntry[],
    /** What a code says; it must stay rendered. */
    dialog: opened && (
      <CodeDialog
        text={opened.text}
        open={opened.open}
        onOpenChange={(open) => setOpened((current) => current && { ...current, open })}
      />
    ),
    /** Says whether it took the key, which selects all of the text while it shows. */
    onKey: (event: KeyboardEvent) => {
      if (!on || !layer.current || !isShortcut(event, ALL)) return false
      selectAll(layer.current)
      return true
    },
  }
}

import { useQuery } from '@tanstack/react-query'
import { CopyIcon, ScanTextIcon } from 'lucide-react'
import { type KeyboardEvent, useRef, useState } from 'react'
import { toast } from 'sonner'

import { ActionButton } from '@/components/selection/action-button'
import { Button } from '@/components/ui/button'
import { assetTextQuery } from '@/lib/api/endpoints'
import type { Asset } from '@/lib/api/schema.gen'
import type { ActionEntry } from '@/lib/entries'
import { wholeText } from '@/lib/photo-text'
import { isShortcut } from '@/lib/shortcuts'
import { m } from '@/paraglide/messages'

import type { ShownPhoto } from './face-tags'
import { PhotoText } from './photo-text'
import { untouchedResource } from './resource'
import { selectAll } from './text-selection'
import { GLASS } from './toolbar-button'

export const TEXT_KEY = 'W'
const ALL = 'Control+A'

/**
 * The text in the photo of the viewer: shown on it once asked for, until the viewer closes. After a search for `find`,
 * the words found are marked until it is asked for or put away. `still` is off while something else is over the photo,
 * and `compared` while the photo shows as it was taken: without its edit, the text is elsewhere and may be more.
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
  const lines = data?.lines ?? []
  const there = lines.length > 0
  const on = asked === true && there
  const toggle = () => setAsked(!on)
  const label = on ? m.viewer_text_hide() : m.viewer_text_show()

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
        ? (shown: ShownPhoto) => <PhotoText lines={lines} shown={shown} readable={on} layer={layer} />
        : undefined,
    /** Shows and hides it, for the menus. */
    entries: (there
      ? [{ key: 'text', label, icon: ScanTextIcon, shortcut: TEXT_KEY, run: toggle }]
      : []) satisfies ActionEntry[],
    button: (className: string) =>
      there && (
        <ActionButton
          label={m.viewer_text()}
          shortcut={TEXT_KEY}
          icon={ScanTextIcon}
          pressed={on}
          className={className}
          onClick={toggle}
        />
      ),
    copy: on && legible && (
      <Button variant="ghost" className={`${GLASS} rounded-full text-foreground`} onClick={() => void copyAll()}>
        <CopyIcon data-icon="inline-start" />
        {m.viewer_text_copy()}
      </Button>
    ),
    /** Says whether it took the key, which selects all of the text while it shows. */
    onKey: (event: KeyboardEvent) => {
      if (!on || !layer.current || !isShortcut(event, ALL)) return false
      selectAll(layer.current)
      return true
    },
  }
}

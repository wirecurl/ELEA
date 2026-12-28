import { cn } from 'cn'
import { HeartIcon } from 'lucide-react'
import type { Dispatch, Ref, SetStateAction } from 'react'

import { EntryContextMenu, EntryMenu } from '@/components/entry-menus'
import { IconButton } from '@/components/icon-button'
import { LoadError } from '@/components/load-error'
import { Stars } from '@/components/star-rating'
import { TOOLBAR_BUTTON } from '@/components/viewer/toolbar-button'
import type { Withheld } from '@/components/zoom/resolution'
import { ZoomPane } from '@/components/zoom/zoom-pane'
import { formatWallClock } from '@/lib/format'
import type { View } from '@/lib/zoom'
import { m } from '@/paraglide/messages'

import type { ComparedPhoto } from './use-compared-photos'
import { usePhotoEntries } from './use-photo-entries'

/** One photo of the comparison with its number and marks; while it has the focus, the keys act on it. */
export function ComparisonPane({
  ref,
  number,
  photo,
  failure,
  size,
  focused,
  view,
  setView,
  withheld,
  takeOut,
  onFocus,
}: {
  ref: Ref<HTMLElement>
  number: number
  /** Missing when it could not be loaded, as `failure` says. */
  photo: ComparedPhoto | undefined
  failure?: { error: unknown; refetch: () => unknown }
  size: { width: number; height: number }
  focused: boolean
  view: View
  setView: Dispatch<SetStateAction<View>>
  withheld: Withheld | undefined
  takeOut: { blocked?: string; run: () => void }
  onFocus: () => void
}) {
  const { out, groups } = usePhotoEntries(photo, takeOut)
  const favourite = photo?.asset?.favourite ?? false
  const rating = photo?.asset?.rating ?? undefined
  const name = m.compare_photo({ number })
  const label = [
    name,
    photo?.capturedLocal && formatWallClock(photo.capturedLocal),
    favourite && m.tile_favourite(),
    rating !== undefined && m.rating_stars({ count: rating }),
  ]
    .filter(Boolean)
    .join(', ')

  return (
    <EntryContextMenu
      groups={groups}
      render={
        <section
          ref={ref}
          aria-label={label}
          aria-current={focused}
          tabIndex={focused ? 0 : -1}
          onFocus={onFocus}
          onPointerDown={onFocus}
          style={size}
          className="group/pane relative shrink-0 overflow-hidden rounded-lg outline-none after:pointer-events-none after:absolute after:inset-0 after:rounded-lg aria-[current=true]:after:ring-2 aria-[current=true]:after:ring-primary aria-[current=true]:after:ring-inset"
        />
      }
    >
      {photo ? (
        <ZoomPane
          key={photo.picture.preview}
          picture={photo.picture}
          view={view}
          setView={setView}
          withheld={withheld}
          label={name}
        />
      ) : (
        failure && (
          <div className="flex size-full items-center justify-center overflow-y-auto p-4 pt-14">
            <LoadError error={failure.error} onRetry={() => void failure.refetch()} />
          </div>
        )
      )}
      <div
        aria-hidden
        className="pointer-events-none absolute top-2 left-2 flex h-6 items-center gap-1.5 rounded-full bg-scrim px-2.5 text-xs font-semibold text-scrim-foreground tabular-nums backdrop-blur-sm"
      >
        {number}
        {favourite && <HeartIcon className="size-3 fill-current" />}
        {rating !== undefined && <Stars rating={rating} />}
      </div>
      <div
        className={cn(
          'absolute top-1.5 right-1.5 flex gap-1 transition-opacity',
          'opacity-0 group-hover/pane:opacity-100 group-aria-[current=true]/pane:opacity-100 has-aria-expanded:opacity-100 pointer-coarse:opacity-100',
        )}
      >
        <EntryMenu label={m.menu_more()} groups={groups} className={TOOLBAR_BUTTON} />
        <IconButton
          label={out.label}
          shortcut={out.shortcut}
          blocked={out.blocked}
          onClick={out.run}
          className={TOOLBAR_BUTTON}
        >
          <out.icon />
        </IconButton>
      </div>
    </EntryContextMenu>
  )
}

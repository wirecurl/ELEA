import { PinIcon } from 'lucide-react'
import { toast } from 'sonner'

import { EntryContextMenu } from '@/components/entry-menus'
import { EntryButton } from '@/components/selection/entry-buttons'
import { Thumbnail } from '@/components/timeline/thumbnail'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import type { StackAssets } from '@/lib/api/schema.gen'
import { useCommand } from '@/lib/commands/use-command'
import type { ActionEntry } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import { thumbhashUrl } from '@/lib/thumbhash'
import { m } from '@/paraglide/messages'

import { GLASS } from './toolbar-button'

/** The assets of a stack as small thumbnails to step through, with a way to make the shown one the key photo. */
export function StackStrip({
  stack,
  assetId,
  onShow,
}: {
  stack: StackAssets
  assetId: string
  onShow: (id: string) => void
}) {
  const command = useCommand()
  const count = stack.assets.length
  const makeKey = (id: string): ActionEntry => ({
    key: 'key-photo',
    label: m.action_make_key_photo(),
    icon: PinIcon,
    run: () =>
      command.mutate(
        { type: 'setStackKey', assetId: id },
        { onSuccess: () => toast.success(m.viewer_key_photo_set()) },
      ),
  })
  return (
    <div className={`${GLASS} flex max-w-full min-w-0 items-center gap-1 rounded-2xl p-1`}>
      <ToggleGroup
        data-stack-strip
        aria-label={m.viewer_stack({ count, shown: formatCount(count) })}
        value={[assetId]}
        onValueChange={(value) => {
          const [picked] = value
          if (picked !== undefined && picked !== assetId) onShow(picked)
        }}
        spacing={1}
        className="max-w-full overflow-x-auto p-0.5"
      >
        {stack.assets.map((asset, index) => {
          const key = asset.id === stack.keyAssetId
          const position = m.viewer_stack_position({ position: formatCount(index + 1), count: formatCount(count) })
          return (
            <EntryContextMenu
              key={asset.id}
              groups={[key ? [] : [makeKey(asset.id)]]}
              render={
                <ToggleGroupItem
                  value={asset.id}
                  // The arrow keys move the focus along the strip; the asset shown follows it.
                  onFocus={() => asset.id !== assetId && onShow(asset.id)}
                  aria-label={key ? `${position}, ${m.viewer_stack_key()}` : position}
                  className="relative size-11 min-w-11 overflow-hidden rounded-lg bg-muted bg-cover bg-center p-0 opacity-70 aria-pressed:opacity-100 aria-pressed:ring-2 aria-pressed:ring-primary sm:size-12"
                  style={{ backgroundImage: asset.thumbhash ? `url(${thumbhashUrl(asset.thumbhash)})` : undefined }}
                />
              }
            >
              <Thumbnail id={asset.id} version={asset.thumbhash} lazy />
              {key && (
                <span
                  aria-hidden
                  className="absolute bottom-1 left-1/2 size-1.5 -translate-x-1/2 rounded-full bg-scrim-foreground shadow"
                />
              )}
            </EntryContextMenu>
          )
        })}
      </ToggleGroup>
      {assetId !== stack.keyAssetId && stack.assets.some((asset) => asset.id === assetId) && (
        <EntryButton entry={makeKey(assetId)} className="shrink-0 rounded-full" />
      )}
    </div>
  )
}

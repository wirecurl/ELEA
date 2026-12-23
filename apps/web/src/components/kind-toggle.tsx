import { ImageIcon, VideoIcon } from 'lucide-react'

import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import type { AssetKind } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

const KINDS: { value: AssetKind; label: () => string; icon: typeof ImageIcon }[] = [
  { value: 'image', label: m.search_kind_image, icon: ImageIcon },
  { value: 'video', label: m.search_kind_video, icon: VideoIcon },
]

const isKind = (value: unknown): value is AssetKind => KINDS.some((kind) => kind.value === value)

/** Chooses photos or videos; none chosen means both. */
export function KindToggle({
  kind,
  onChange,
}: {
  kind: AssetKind | undefined
  onChange: (kind: AssetKind | undefined) => void
}) {
  return (
    <ToggleGroup
      aria-label={m.search_kind()}
      variant="outline"
      size="sm"
      spacing={0}
      value={kind ? [kind] : []}
      // Pressing the chosen kind again leaves none chosen.
      onValueChange={([next]: unknown[]) => onChange(isKind(next) ? next : undefined)}
    >
      {KINDS.map(({ value, label, icon: Icon }) => (
        <ToggleGroupItem key={value} value={value}>
          <Icon data-icon="inline-start" />
          {label()}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  )
}

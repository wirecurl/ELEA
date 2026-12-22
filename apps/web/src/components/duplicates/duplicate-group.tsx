import { useMutation, useQuery, useQueryClient, useSuspenseQuery } from '@tanstack/react-query'
import { HeartIcon, MapPinIcon } from 'lucide-react'
import { useId, useState } from 'react'
import { toast } from 'sonner'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardFooter, CardHeader, CardTitle } from '@/components/ui/card'
import { Field, FieldLabel, FieldLegend, FieldSet } from '@/components/ui/field'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { dismissDuplicates, duplicatesQuery, librariesQuery, meQuery, thumbnailUrl } from '@/lib/api/endpoints'
import type { DuplicateAsset, DuplicateGroup as Group, KeepReason } from '@/lib/api/schema.gen'
import { sendCommand } from '@/lib/commands/send'
import { formatBytes, formatDuration, formatWallClock } from '@/lib/format'
import { thumbhashUrl } from '@/lib/thumbhash'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

const REASONS: Record<KeepReason, () => string> = {
  sharedLibrary: m.duplicates_reason_shared_library,
  morePixels: m.duplicates_reason_more_pixels,
  originalFormat: m.duplicates_reason_original_format,
  moreMetadata: m.duplicates_reason_more_metadata,
  largerFile: m.duplicates_reason_larger_file,
  arrivedFirst: m.duplicates_reason_arrived_first,
}

const FORMATS = new Map([
  ['image/jpeg', 'JPEG'],
  ['image/heic', 'HEIC'],
  ['image/heif', 'HEIF'],
  ['image/avif', 'AVIF'],
  ['image/png', 'PNG'],
  ['image/webp', 'WebP'],
  ['image/tiff', 'TIFF'],
  ['image/gif', 'GIF'],
  ['video/mp4', 'MP4'],
  ['video/quicktime', 'MOV'],
])

/** The file format as people know it, such as "HEIC" or "JPEG + RAW". */
function formatName(asset: DuplicateAsset): string | undefined {
  const name = asset.mimeType
    ? (FORMATS.get(asset.mimeType) ?? asset.mimeType.split('/').at(-1)?.toUpperCase())
    : undefined
  return asset.raw ? [name, 'RAW'].filter(Boolean).join(' + ') : name
}

/** Pixels, format and size: what tells the files apart at a glance. */
function fileFacts(asset: DuplicateAsset): string {
  return [
    asset.width && asset.height ? m.info_pixels({ width: asset.width, height: asset.height }) : undefined,
    formatName(asset),
    formatBytes(asset.size),
    asset.kind === 'video' && typeof asset.durationMs === 'number' ? formatDuration(asset.durationMs) : undefined,
  ]
    .filter(Boolean)
    .join(' · ')
}

/** One suggestion: its assets side by side, which to keep, conflicts to settle, and the way to merge or dismiss. */
export function DuplicateGroup({ group, trashDays }: { group: Group; trashDays: number }) {
  const queryClient = useQueryClient()
  const { data: me } = useSuspenseQuery(meQuery)
  const titleId = useId()
  const [suggested] = group.assets
  const [keep, setKeep] = useState(suggested?.id)
  const [captionFrom, setCaptionFrom] = useState<string>()
  const [captureFrom, setCaptureFrom] = useState<string>()
  const byId = new Map(group.assets.map((asset) => [asset.id, asset]))
  const captionMissing = group.captionChoices.length > 0 && !captionFrom
  const captureMissing = group.captureChoices.length > 0 && !captureFrom
  const undecided = captionMissing || captureMissing

  const settled = () => queryClient.invalidateQueries({ queryKey: duplicatesQuery.queryKey })
  const merge = useMutation({
    mutationFn: () =>
      sendCommand({
        type: 'mergeDuplicates',
        groupId: group.id,
        assetIds: group.assets.map((asset) => asset.id),
        keepAssetId: keep,
        captionFrom,
        captureFrom,
      }),
    onSuccess: async () => {
      toast.success(m.duplicates_merged())
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ['timeline'] }),
        queryClient.invalidateQueries({ queryKey: ['assets'] }),
      ])
    },
    onError: toastError,
    onSettled: settled,
  })
  const dismiss = useMutation({
    mutationFn: () => dismissDuplicates(group.id),
    onSuccess: () => toast.success(m.duplicates_dismissed()),
    onError: toastError,
    onSettled: settled,
  })
  const pending = merge.isPending || dismiss.isPending

  if (!suggested) return null
  const personalCopy = group.kind === 'personalCopy'
  const title = personalCopy
    ? m.duplicates_personal_copy_title()
    : suggested.kind === 'video'
      ? m.duplicates_similar_video({ count: group.assets.length })
      : m.duplicates_similar_photo({ count: group.assets.length })

  return (
    <Card role="region" aria-labelledby={titleId}>
      <CardHeader>
        <CardTitle id={titleId} className="text-headline">
          {title}
        </CardTitle>
        <CardDescription>
          {personalCopy ? m.duplicates_personal_copy_description() : m.duplicates_similar_description()}
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-6">
        <RadioGroup
          value={keep}
          onValueChange={(value: string) => setKeep(value)}
          aria-label={m.duplicates_keep_legend()}
          className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-4"
        >
          {group.assets.map((asset) => (
            <AssetChoice
              key={asset.id}
              asset={asset}
              reason={asset.id === suggested.id ? REASONS[group.keepReason]() : undefined}
              keepable={!personalCopy || asset.libraryId !== me.personalLibraryId}
              disabled={pending}
            />
          ))}
        </RadioGroup>
        {group.captionChoices.length > 0 && (
          <Choice
            legend={m.duplicates_caption_legend()}
            value={captionFrom}
            onChange={setCaptionFrom}
            disabled={pending}
            items={group.captionChoices.map((id) => ({ value: id, label: byId.get(id)?.caption ?? '' }))}
          />
        )}
        {group.captureChoices.length > 0 && (
          <Choice
            legend={m.duplicates_capture_legend()}
            value={captureFrom}
            onChange={setCaptureFrom}
            disabled={pending}
            items={group.captureChoices.map((id) => {
              const capture = byId.get(id)?.capture
              return { value: id, label: capture ? formatWallClock(capture.local) : '' }
            })}
          />
        )}
      </CardContent>
      <CardFooter className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3">
        <p className="min-w-0 flex-1 text-sm text-pretty text-muted-foreground">
          {captionMissing && captureMissing
            ? m.duplicates_choose()
            : captionMissing
              ? m.duplicates_choose_caption()
              : captureMissing
                ? m.duplicates_choose_capture()
                : m.duplicates_trash_note({ days: trashDays })}
        </p>
        <div className="flex gap-2">
          <Button variant="outline" disabled={pending} onClick={() => dismiss.mutate()}>
            {m.duplicates_dismiss()}
          </Button>
          <Button disabled={pending || undecided} onClick={() => merge.mutate()}>
            {m.duplicates_merge()}
          </Button>
        </div>
      </CardFooter>
    </Card>
  )
}

function AssetChoice({
  asset,
  reason,
  keepable,
  disabled,
}: {
  asset: DuplicateAsset
  /** Why the server suggests keeping it; only the suggested one has a reason. */
  reason: string | undefined
  keepable: boolean
  disabled: boolean
}) {
  const libraries = useQuery(librariesQuery)
  const library = libraries.data?.find((entry) => entry.id === asset.libraryId)
  const libraryName =
    library?.kind === 'personal' ? m.library_personal() : (library?.name ?? (library && m.library_shared()))
  const [loaded, setLoaded] = useState(true)
  const placeholder = asset.thumbhash ? thumbhashUrl(asset.thumbhash) : undefined
  const facts = fileFacts(asset)

  return (
    <label className="flex min-w-0 cursor-pointer flex-col overflow-hidden rounded-2xl ring-1 ring-border transition-shadow duration-150 has-data-checked:ring-2 has-data-checked:ring-primary has-data-disabled:cursor-default motion-reduce:transition-none">
      <span
        className="aspect-square bg-muted bg-contain bg-center bg-no-repeat"
        style={{ backgroundImage: placeholder ? `url(${placeholder})` : undefined }}
      >
        {loaded && (
          <img
            src={thumbnailUrl(asset.id)}
            alt=""
            decoding="async"
            draggable={false}
            onError={() => setLoaded(false)}
            className="size-full object-contain"
          />
        )}
      </span>
      <span className="flex flex-col gap-1 p-3 text-sm">
        {reason && (
          <Badge className="mb-1 h-auto min-h-5 text-left whitespace-normal">
            {m.duplicates_suggested({ reason })}
          </Badge>
        )}
        <span className="flex items-center gap-2 font-medium">
          <RadioGroupItem
            value={asset.id}
            disabled={disabled || !keepable}
            aria-label={m.duplicates_keep_asset({ description: facts })}
          />
          {m.duplicates_keep()}
        </span>
        <span className="tabular-nums">{facts}</span>
        <span className="text-muted-foreground">
          {asset.capture ? formatWallClock(asset.capture.local) : m.info_no_capture_time()}
        </span>
        {asset.caption && <span className="line-clamp-2 break-words">{asset.caption}</span>}
        <span className="flex flex-wrap gap-x-3 gap-y-1 text-muted-foreground">
          {asset.favourite && (
            <span className="flex items-center gap-1">
              <HeartIcon aria-hidden className="size-3.5" />
              {m.duplicates_favourite()}
            </span>
          )}
          {asset.albumCount > 0 && <span>{m.duplicates_albums({ count: asset.albumCount })}</span>}
          {asset.hasLocation && (
            <span className="flex items-center gap-1">
              <MapPinIcon aria-hidden className="size-3.5" />
              {m.duplicates_location()}
            </span>
          )}
          {libraryName && <span>{libraryName}</span>}
        </span>
      </span>
    </label>
  )
}

function Choice({
  legend,
  value,
  onChange,
  items,
  disabled,
}: {
  legend: string
  value: string | undefined
  onChange: (value: string) => void
  items: { value: string; label: string }[]
  disabled: boolean
}) {
  const id = useId()
  return (
    <FieldSet>
      <FieldLegend variant="label">{legend}</FieldLegend>
      <RadioGroup value={value ?? null} onValueChange={(next: string) => onChange(next)} className="gap-2">
        {items.map((item) => (
          <Field key={item.value} orientation="horizontal">
            <RadioGroupItem id={`${id}-${item.value}`} value={item.value} disabled={disabled} />
            <FieldLabel htmlFor={`${id}-${item.value}`} className="font-normal">
              {item.label}
            </FieldLabel>
          </Field>
        ))}
      </RadioGroup>
    </FieldSet>
  )
}

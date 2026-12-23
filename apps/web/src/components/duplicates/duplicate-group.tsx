import { useQuery } from '@tanstack/react-query'
import { cn } from 'cn'
import { ColumnsIcon } from 'lucide-react'
import { useId, useState } from 'react'

import { EntryContextMenu } from '@/components/entry-menus'
import { MediaBadge } from '@/components/media-badge'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardAction, CardContent, CardDescription, CardFooter, CardHeader, CardTitle } from '@/components/ui/card'
import { Field, FieldLabel, FieldLegend, FieldSet } from '@/components/ui/field'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { librariesQuery, uneditedThumbnailUrl } from '@/lib/api/endpoints'
import type { DuplicateAsset, DuplicateGroup as Group } from '@/lib/api/schema.gen'
import type { EntryGroups } from '@/lib/entries'
import { type Standout, formatName, standouts } from '@/lib/duplicates/facts'
import { formatBytes, formatDuration, formatWallClock } from '@/lib/format'
import { thumbhashUrl } from '@/lib/thumbhash'
import { m } from '@/paraglide/messages'

import { decisionEntries } from './decision-entries'
import { groupTitle, keepReasonText } from './group-text'
import { type Choice, useDecision } from './use-decision'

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

/**
 * One suggestion in the list: large previews with what sets each asset apart, which to keep, conflicts to settle,
 * and merging or dismissing right here for the easy cases. The comparison opens for a closer look.
 */
export function DuplicateGroup({
  group,
  trashDays,
  onCompare,
  choice,
  onChoose,
}: {
  group: Group
  trashDays: number
  onCompare: () => void
  choice: Choice
  onChoose: (change: Choice) => void
}) {
  const titleId = useId()
  const decision = useDecision(group, trashDays, choice, onChoose)
  const [suggested] = group.assets
  if (!suggested) return null
  const byId = new Map(group.assets.map((asset) => [asset.id, asset]))
  const outstanding = standouts(group.assets)

  return (
    <EntryContextMenu
      groups={decisionEntries(decision, { compare: onCompare })}
      render={<Card role="region" aria-labelledby={titleId} />}
    >
      <CardHeader>
        <CardTitle id={titleId} className="text-headline">
          {groupTitle(group)}
        </CardTitle>
        <CardDescription>
          {group.kind === 'personalCopy'
            ? m.duplicates_personal_copy_description()
            : m.duplicates_similar_description()}
        </CardDescription>
        <CardAction>
          <Button variant="outline" onClick={onCompare}>
            <ColumnsIcon />
            {m.duplicates_compare()}
          </Button>
        </CardAction>
      </CardHeader>
      <CardContent className="flex flex-col gap-6">
        <RadioGroup
          value={decision.keep}
          onValueChange={(value: string) => decision.setKeep(value)}
          aria-label={m.duplicates_keep_legend()}
          className={cn('grid gap-4', group.assets.length === 2 ? 'sm:grid-cols-2' : 'sm:grid-cols-2 lg:grid-cols-3')}
        >
          {group.assets.map((asset, index) => (
            <AssetChoice
              key={asset.id}
              asset={asset}
              number={index + 1}
              reason={asset.id === suggested.id ? keepReasonText(group.keepReason) : undefined}
              standouts={outstanding.get(asset.id) ?? []}
              keepable={decision.keepable(asset)}
              disabled={decision.pending}
              onOpen={onCompare}
              menu={decisionEntries(decision, {
                compare: onCompare,
                keep:
                  asset.id !== decision.keep && decision.keepable(asset)
                    ? { run: () => decision.setKeep(asset.id) }
                    : undefined,
              })}
            />
          ))}
        </RadioGroup>
        {group.captionChoices.length > 0 && (
          <Choice
            legend={m.duplicates_caption_legend()}
            value={decision.captionFrom}
            onChange={decision.setCaptionFrom}
            disabled={decision.pending}
            items={group.captionChoices.map((id) => ({ value: id, label: byId.get(id)?.caption ?? '' }))}
          />
        )}
        {group.captureChoices.length > 0 && (
          <Choice
            legend={m.duplicates_capture_legend()}
            value={decision.captureFrom}
            onChange={decision.setCaptureFrom}
            disabled={decision.pending}
            items={group.captureChoices.map((id) => {
              const capture = byId.get(id)?.capture
              return { value: id, label: capture ? formatWallClock(capture.local) : '' }
            })}
          />
        )}
      </CardContent>
      <CardFooter className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3">
        <p className="min-w-48 flex-1 text-sm text-pretty text-muted-foreground">{decision.note}</p>
        <div className="flex gap-2">
          <Button variant="outline" disabled={decision.pending} onClick={decision.dismiss}>
            {m.duplicates_dismiss()}
          </Button>
          <Button disabled={!decision.canMerge} onClick={decision.merge}>
            {m.duplicates_merge()}
          </Button>
        </div>
      </CardFooter>
    </EntryContextMenu>
  )
}

function AssetChoice({
  asset,
  number,
  reason,
  standouts,
  keepable,
  disabled,
  onOpen,
  menu,
}: {
  asset: DuplicateAsset
  number: number
  /** Why the server suggests keeping it; only the suggested one has a reason. */
  reason: string | undefined
  standouts: Standout[]
  keepable: boolean
  disabled: boolean
  onOpen: () => void
  menu: EntryGroups
}) {
  const libraries = useQuery(librariesQuery)
  const library = libraries.data?.find((entry) => entry.id === asset.libraryId)
  const libraryName =
    library?.kind === 'personal' ? m.library_personal() : (library?.name ?? (library && m.library_shared()))
  const [loaded, setLoaded] = useState(true)
  const placeholder = asset.thumbhash ? thumbhashUrl(asset.thumbhash) : undefined
  const facts = fileFacts(asset)

  return (
    <EntryContextMenu
      groups={menu}
      render={
        <div className="flex min-w-0 flex-col overflow-hidden rounded-2xl ring-1 ring-border transition-shadow duration-150 has-data-checked:ring-2 has-data-checked:ring-primary motion-reduce:transition-none" />
      }
    >
      <button
        type="button"
        tabIndex={-1}
        aria-hidden
        onClick={onOpen}
        className="relative aspect-[4/3] cursor-zoom-in bg-muted bg-contain bg-center bg-no-repeat"
        style={{ backgroundImage: placeholder ? `url(${placeholder})` : undefined }}
      >
        {loaded && (
          <img
            src={uneditedThumbnailUrl(asset.id)}
            alt=""
            decoding="async"
            draggable={false}
            onError={() => setLoaded(false)}
            className="size-full object-contain"
          />
        )}
        <MediaBadge className="absolute top-2 left-2">{number}</MediaBadge>
      </button>
      <label className="flex cursor-pointer flex-col gap-2 p-3 text-sm has-data-disabled:cursor-default">
        {reason && (
          <Badge className="h-auto min-h-5 self-start text-left whitespace-normal">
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
        {standouts.length > 0 && (
          <span className="flex flex-wrap gap-1" aria-label={m.duplicates_standouts()}>
            {standouts.map((standout) => (
              <Badge key={standout.key} variant="secondary">
                {standout.label}
              </Badge>
            ))}
          </span>
        )}
        <span className="text-muted-foreground">
          {asset.capture ? formatWallClock(asset.capture.local) : m.info_no_capture_time()}
        </span>
        {asset.edited && <span className="text-muted-foreground">{m.duplicates_edited()}</span>}
        {asset.caption && <span className="line-clamp-2 break-words">{asset.caption}</span>}
        {libraryName && <span className="text-muted-foreground">{libraryName}</span>}
      </label>
    </EntryContextMenu>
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

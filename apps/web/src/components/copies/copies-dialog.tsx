import { useMutation, useQuery } from '@tanstack/react-query'
import { CircleAlertIcon } from 'lucide-react'
import { type FormEvent, useId, useRef, useState } from 'react'

import { TextField } from '@/components/text-field'
import { Alert, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Field, FieldContent, FieldDescription, FieldGroup, FieldLabel, FieldTitle } from '@/components/ui/field'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { isApiError } from '@/lib/api/client'
import { assetQuery, createCopies, serverInfoQuery } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { AssetKind, CopyRequest } from '@/lib/api/schema.gen'
import {
  COPY_VERSIONS_SINCE,
  loadChoice,
  longestSide,
  MAX_TEXT,
  saveChoice,
  type Side,
  SIDES,
  textLength,
} from '@/lib/copies'
import { formatCount } from '@/lib/format'
import { statesOf } from '@/lib/versions'
import { m } from '@/paraglide/messages'

import { followCopies } from './follow-copies'
import { VersionChoice } from './version-choice'

interface Copied {
  id: string
  kind: AssetKind
  livePhoto: boolean
}

const SIDE_NAMES: Record<Side, () => string> = {
  '2048': () => m.copies_side({ pixels: 2048 }),
  '4096': () => m.copies_side({ pixels: 4096 }),
  full: m.copies_side_full,
}

/** What a photo that is copied alone can be copied as; nothing when that is only what it shows. */
function useVersionsOf(assets: readonly Copied[]) {
  const server = useQuery(serverInfoQuery)
  const [only, ...others] = assets
  const isOffered = (server.data?.copying ?? 0) >= COPY_VERSIONS_SINCE && only?.kind === 'image' && others.length === 0
  const photo = useQuery({ ...assetQuery(only?.id ?? ''), enabled: isOffered }).data
  // What was picked of them, by its key; before that it is what the photo shows.
  const [keys, setKeys] = useState<ReadonlySet<string>>()
  if (!isOffered || !photo?.versions?.length) return undefined
  const states = statesOf(photo)
  const chosen = states.filter(({ key, isCurrent }) => keys?.has(key) ?? isCurrent)
  return { photo, states, chosen, choose: setKeys }
}

/** Asks how copies to pass on are to be and has them made. `assets` is kept by the caller after closing. */
export function CopiesDialog({
  open,
  onOpenChange,
  assets,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  assets: readonly Copied[]
}) {
  const content = useRef<HTMLDivElement>(null)
  const order = useMutation({
    mutationFn: createCopies,
    onSuccess: ({ id }, { assetIds, longestSide: side, versions = [] }) => {
      onOpenChange(false)
      const items = assetIds.flatMap((assetId) =>
        versions.length > 0 ? versions.map((_, version) => ({ assetId, version })) : { assetId },
      )
      void followCopies(id, items, side === undefined)
    },
  })
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (order.isPending) return
        order.reset()
        onOpenChange(next)
      }}
    >
      <DialogContent
        ref={content}
        // The version that goes along, as the first of many would have it scrolled out of sight.
        initialFocus={() => content.current?.querySelector<HTMLElement>('[aria-pressed="true"]') ?? true}
      >
        {open && (
          <CopiesForm
            assets={assets}
            pending={order.isPending}
            error={order.error}
            onEdit={order.reset}
            onOrder={(request) => order.mutate(request)}
          />
        )}
      </DialogContent>
    </Dialog>
  )
}

function CopiesForm({
  assets,
  pending,
  error,
  onEdit,
  onOrder,
}: {
  assets: readonly Copied[]
  pending: boolean
  error: Error | null
  onEdit: () => void
  onOrder: (request: CopyRequest) => void
}) {
  const id = useId()
  const versions = useVersionsOf(assets)
  const chosen = versions?.chosen
  const count = chosen?.length ?? assets.length
  const hasVideos = assets.some(({ kind }) => kind === 'video')
  const hasPhotos = assets.some(({ kind }) => kind === 'image')
  const [saved] = useState(loadChoice)
  const [side, setSide] = useState(hasPhotos || saved.side === 'full' ? saved.side : '2048')
  const [keepPlace, setKeepPlace] = useState(false)
  const [hasText, setHasText] = useState(false)
  const [text, setText] = useState(saved.text)
  const [textError, setTextError] = useState<string>()
  // A video has one smaller size.
  const sides = hasPhotos ? SIDES : (['2048', 'full'] as const)

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const length = textLength(text)
    if (hasText && (length === 0 || length > MAX_TEXT)) {
      setTextError(length === 0 ? m.copies_text_missing() : m.copies_text_long({ shown: formatCount(MAX_TEXT) }))
      return
    }
    saveChoice({ side: hasPhotos || side === 'full' ? side : saved.side, text: hasText ? text.trim() : saved.text })
    onOrder({
      assetIds: assets.map((asset) => asset.id),
      longestSide: longestSide(side),
      keepPlace,
      text: hasText ? text.trim() : undefined,
      // What shows alone is an order that every server knows.
      versions: chosen?.every(({ isCurrent }) => isCurrent)
        ? undefined
        : chosen?.map(({ edit, style }) => ({ edit, style })),
    })
  }

  const notDrawable = isApiError(error, 'text_not_drawable')
  const sideHints = [
    hasVideos && side !== 'full' && hasPhotos && m.copies_videos_light(),
    hasVideos && side !== 'full' && !hasPhotos && m.copies_video_light(),
    assets.some(({ livePhoto }) => livePhoto) && m.copies_live_photos(),
  ].filter((hint) => hint !== false)
  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-6">
      <DialogHeader>
        <DialogTitle>{m.copies_title({ count })}</DialogTitle>
        <DialogDescription>{m.copies_description()}</DialogDescription>
      </DialogHeader>
      <FieldGroup className="min-w-0 gap-5">
        {versions && (
          <VersionChoice
            photo={versions.photo}
            states={versions.states}
            chosen={versions.chosen}
            onChoose={(keys) => {
              versions.choose(keys)
              onEdit()
            }}
          />
        )}
        <Field>
          <FieldTitle id={`${id}-side`}>{m.copies_size()}</FieldTitle>
          <ToggleGroup
            aria-labelledby={`${id}-side`}
            aria-describedby={sideHints.length > 0 ? `${id}-side-hint` : undefined}
            variant="outline"
            size="sm"
            className="flex-wrap"
            value={[side]}
            onValueChange={([next]: unknown[]) => {
              // Pressing the chosen one again would leave none chosen; it stays.
              const chosen = sides.find((value) => value === next)
              if (chosen) setSide(chosen)
            }}
          >
            {sides.map((value) => (
              <ToggleGroupItem key={value} value={value}>
                {!hasPhotos && value !== 'full' ? m.copies_side_light() : SIDE_NAMES[value]()}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
          {sideHints.length > 0 && <FieldDescription id={`${id}-side-hint`}>{sideHints.join(' ')}</FieldDescription>}
        </Field>
        <Field orientation="horizontal">
          <FieldContent>
            <FieldLabel htmlFor={`${id}-place`}>{m.copies_place()}</FieldLabel>
            <FieldDescription id={`${id}-place-hint`}>{m.copies_place_hint()}</FieldDescription>
          </FieldContent>
          <Switch
            id={`${id}-place`}
            aria-describedby={`${id}-place-hint`}
            checked={keepPlace}
            onCheckedChange={setKeepPlace}
          />
        </Field>
        {hasPhotos && (
          <Field orientation="horizontal">
            <FieldContent>
              <FieldLabel htmlFor={`${id}-text`}>{m.copies_text()}</FieldLabel>
              <FieldDescription id={`${id}-text-hint`}>
                {hasVideos ? m.copies_text_hint_videos() : m.copies_text_hint()}
              </FieldDescription>
            </FieldContent>
            <Switch
              id={`${id}-text`}
              aria-describedby={`${id}-text-hint`}
              checked={hasText}
              onCheckedChange={setHasText}
            />
          </Field>
        )}
        {hasText && (
          <TextField
            label={m.copies_text_label()}
            value={text}
            autoFocus
            error={textError ?? (notDrawable ? errorMessage(error) : undefined)}
            onChange={(event) => {
              setText(event.target.value)
              setTextError(undefined)
              onEdit()
            }}
          />
        )}
      </FieldGroup>
      <p className="text-muted-foreground">{m.copies_names({ count })}</p>
      {error && !notDrawable && (
        <Alert variant="destructive">
          <CircleAlertIcon />
          <AlertTitle>{errorMessage(error)}</AlertTitle>
        </Alert>
      )}
      <DialogFooter>
        <DialogClose render={<Button variant="outline" disabled={pending} />}>{m.ui_cancel()}</DialogClose>
        <Button type="submit" disabled={pending || count === 0}>
          {pending && <Spinner data-icon="inline-start" />}
          {m.copies_make({ count })}
        </Button>
      </DialogFooter>
    </form>
  )
}

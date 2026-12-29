import { useMutation } from '@tanstack/react-query'
import { CircleAlertIcon } from 'lucide-react'
import { type FormEvent, useId, useState } from 'react'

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
import { createCopies } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { AssetKind, CopyRequest } from '@/lib/api/schema.gen'
import { loadChoice, longestSide, MAX_TEXT, saveChoice, type Side, SIDES, textLength } from '@/lib/copies'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

import { followCopies } from './follow-copies'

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
  const order = useMutation({
    mutationFn: createCopies,
    onSuccess: ({ id }, { assetIds, longestSide: side }) => {
      onOpenChange(false)
      void followCopies(id, assetIds, side === undefined)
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
      <DialogContent>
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
  const count = assets.length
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
      <FieldGroup className="gap-5">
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
        <Button type="submit" disabled={pending}>
          {pending && <Spinner data-icon="inline-start" />}
          {m.copies_make({ count })}
        </Button>
      </DialogFooter>
    </form>
  )
}

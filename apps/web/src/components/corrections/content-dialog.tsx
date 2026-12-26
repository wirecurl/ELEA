import { useQuery } from '@tanstack/react-query'
import { type FormEvent, useId, useState } from 'react'

import { LoadError } from '@/components/load-error'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Field, FieldGroup, FieldLabel } from '@/components/ui/field'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { assetQuery } from '@/lib/api/endpoints'
import type { AssetTraits, PhotoContent } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

import { useContentCorrection } from './use-content-correction'

const LABELS: readonly { content: PhotoContent; label: () => string }[] = [
  { content: 'document', label: m.content_document },
  { content: 'receipt', label: m.content_receipt },
  { content: 'handwriting', label: m.content_handwriting },
  { content: 'illustration', label: m.content_illustration },
]

/** Corrects what a photo was recognised as. */
export function ContentDialog({
  assetId,
  open,
  onOpenChange,
  onRemoved,
}: {
  assetId: string
  open: boolean
  onOpenChange: (open: boolean) => void
  /** Hears of each thing the photo is said not to show. */
  onRemoved: (content: PhotoContent) => void
}) {
  const { pending, correct } = useContentCorrection()
  const asset = useQuery({ ...assetQuery(assetId), enabled: open })

  const save = async (traits: AssetTraits, shown: ReadonlySet<PhotoContent>) => {
    const changed = LABELS.map(({ content }) => ({ content, belongs: shown.has(content) })).filter(
      ({ content, belongs }) => belongs !== (traits[content] ?? false),
    )
    // A receipt found to be a document too shows only as a receipt, and would turn into a document once it is none.
    const mayTurn = traits.receipt && !traits.document && !shown.has('receipt') && !shown.has('document')
    const changes = mayTurn ? [{ content: 'document', belongs: false, unseen: true } as const, ...changed] : changed
    const made = await correct([assetId], changes, m.content_changed)
    if (made.length < changes.length) return
    onOpenChange(false)
    for (const { content, belongs } of made) if (!belongs) onRemoved(content)
  }

  return (
    <Dialog open={open} onOpenChange={(next) => pending || onOpenChange(next)}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{m.content_title()}</DialogTitle>
          <DialogDescription>{m.content_description()}</DialogDescription>
        </DialogHeader>
        {asset.data ? (
          <ContentForm
            key={String(open)}
            traits={asset.data.traits}
            pending={pending}
            onSave={(shown) => void save(asset.data.traits, shown)}
          />
        ) : asset.isError ? (
          <LoadError error={asset.error} onRetry={() => void asset.refetch()} />
        ) : (
          <Skeleton role="status" aria-label={m.ui_loading()} className="h-40" />
        )}
      </DialogContent>
    </Dialog>
  )
}

function ContentForm({
  traits,
  pending,
  onSave,
}: {
  traits: AssetTraits
  pending: boolean
  onSave: (shown: ReadonlySet<PhotoContent>) => void
}) {
  const id = useId()
  const [shown, setShown] = useState<ReadonlySet<PhotoContent>>(
    () => new Set(LABELS.map(({ content }) => content).filter((content) => traits[content])),
  )
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    onSave(shown)
  }
  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-6">
      <FieldGroup className="gap-4">
        {LABELS.map(({ content, label }) => (
          <Field key={content} orientation="horizontal">
            <Checkbox
              id={`${id}-${content}`}
              checked={shown.has(content)}
              onCheckedChange={(checked) =>
                setShown((current) => {
                  const next = new Set(current)
                  if (checked) next.add(content)
                  else next.delete(content)
                  return next
                })
              }
            />
            <FieldLabel htmlFor={`${id}-${content}`}>{label()}</FieldLabel>
          </Field>
        ))}
      </FieldGroup>
      <DialogFooter>
        <DialogClose render={<Button variant="outline" disabled={pending} />}>{m.ui_cancel()}</DialogClose>
        <Button type="submit" disabled={pending}>
          {pending && <Spinner data-icon="inline-start" />}
          {m.ui_save()}
        </Button>
      </DialogFooter>
    </form>
  )
}

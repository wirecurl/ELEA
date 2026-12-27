import { useQuery } from '@tanstack/react-query'
import { StarOffIcon } from 'lucide-react'
import { type FormEvent, useId, useState } from 'react'

import { ChipsField } from '@/components/chips-field'
import { LoadError } from '@/components/load-error'
import { StarPicker } from '@/components/star-rating'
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
import { Field, FieldDescription, FieldGroup, FieldLabel, FieldTitle } from '@/components/ui/field'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { Toggle } from '@/components/ui/toggle'
import { keywordsQuery } from '@/lib/api/endpoints'
import type { AssetLabels } from '@/lib/api/schema.gen'
import { formatCount, formatList } from '@/lib/format'
import { isSameKeyword, keywordOf, keywordOptions, MAX_KEYWORDS } from '@/lib/keywords'
import { type KeywordShare, keywordShares, type LabelChange, ratingShares } from '@/lib/label-changes'
import { m } from '@/paraglide/messages'

import { labelsOf, useLabelChange } from './use-label-change'

/**
 * Changes the stars and keywords of any number of assets. It says what all have and what only some do, and leaves alone
 * what is not touched. `ids` is kept by the caller after closing.
 */
export function LabelsDialog({
  open,
  onOpenChange,
  ids,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  ids: readonly string[]
}) {
  const { pending, change } = useLabelChange()
  // Asked anew each time, as others change them meanwhile.
  const labels = useQuery({ queryKey: ['labels', ids], queryFn: () => labelsOf(ids), enabled: open, gcTime: 0 })
  const save = async (next: LabelChange) => {
    if (await change(ids, next)) onOpenChange(false)
  }
  return (
    <Dialog open={open} onOpenChange={(next) => pending || onOpenChange(next)}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{m.info_labels()}</DialogTitle>
          <DialogDescription>
            {m.labels_description({ count: ids.length, shown: formatCount(ids.length) })}
          </DialogDescription>
        </DialogHeader>
        {labels.data ? (
          <LabelsForm assets={labels.data} pending={pending} onSave={(next) => void save(next)} />
        ) : labels.isError ? (
          <LoadError error={labels.error} onRetry={() => void labels.refetch()} />
        ) : (
          <Skeleton role="status" aria-label={m.ui_loading()} className="h-40" />
        )}
      </DialogContent>
    </Dialog>
  )
}

function LabelsForm({
  assets,
  pending,
  onSave,
}: {
  assets: readonly AssetLabels[]
  pending: boolean
  onSave: (change: LabelChange) => void
}) {
  const id = useId()
  const total = assets.length
  const shares = keywordShares(assets)
  const [rating, setRating] = useState<number | null>()
  /** The keywords there are that were ticked for all or for none, by name. */
  const [ticked, setTicked] = useState<ReadonlyMap<string, boolean>>(new Map())
  const [added, setAdded] = useState<readonly string[]>([])
  const tick = (name: string, on: boolean | undefined) =>
    setTicked((current) => {
      const next = new Map(current)
      if (on === undefined) next.delete(name)
      else next.set(name, on)
      return next
    })

  const add = [
    ...shares.filter(({ name, count }) => count < total && ticked.get(name)).map(({ name }) => name),
    ...added,
  ]
  const remove = shares.filter(({ name }) => ticked.get(name) === false).map(({ name }) => name)
  const touched = rating !== undefined || add.length > 0 || remove.length > 0
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    if (touched) onSave({ rating, add, remove })
  }
  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-6">
      <FieldGroup className="gap-5">
        <Stars assets={assets} chosen={rating} onChange={setRating} />
        {shares.length > 0 && (
          <div role="group" aria-labelledby={id} className="flex flex-col gap-2">
            <FieldTitle id={id}>{m.labels_present()}</FieldTitle>
            <div className="-mx-1 flex max-h-56 flex-col gap-2.5 overflow-y-auto p-1">
              {shares.map((share) => (
                <Keyword
                  key={share.name}
                  share={share}
                  total={total}
                  ticked={ticked.get(share.name)}
                  onChange={(on) => tick(share.name, on)}
                />
              ))}
            </div>
          </div>
        )}
        <NewKeywords
          present={shares}
          added={added}
          onChange={(names) => {
            // One that some have already is ticked where it stands.
            const known = names.map((name) => ({
              name,
              share: shares.find((share) => isSameKeyword(share.name, name)),
            }))
            for (const { share } of known) if (share) tick(share.name, true)
            setAdded(known.filter(({ share }) => !share).map(({ name }) => name))
          }}
        />
      </FieldGroup>
      <DialogFooter>
        <DialogClose render={<Button variant="outline" disabled={pending} />}>{m.ui_cancel()}</DialogClose>
        <Button type="submit" disabled={pending || !touched}>
          {pending && <Spinner data-icon="inline-start" />}
          {m.ui_save()}
        </Button>
      </DialogFooter>
    </form>
  )
}

const some = (count: number, total: number) => m.labels_some({ shown: formatCount(count), total: formatCount(total) })

function Stars({
  assets,
  chosen,
  onChange,
}: {
  assets: readonly AssetLabels[]
  /** `null` for none, `undefined` while it is as it was. */
  chosen: number | null | undefined
  onChange: (rating: number | null | undefined) => void
}) {
  const shares = ratingShares(assets)
  const common = shares.length === 1 ? shares[0]?.rating : undefined
  const shown = chosen === undefined ? common : chosen
  return (
    <Field>
      <FieldTitle>{m.rating()}</FieldTitle>
      <div className="flex flex-wrap items-center gap-2">
        <StarPicker label={m.rating()} rating={shown ?? undefined} onChange={(next) => onChange(next ?? null)} />
        <Toggle
          variant="outline"
          size="sm"
          pressed={shown === null}
          onPressedChange={(pressed) => onChange(pressed ? null : undefined)}
        >
          <StarOffIcon data-icon="inline-start" />
          {m.rating_none()}
        </Toggle>
      </div>
      {shares.length > 1 && (
        <FieldDescription>
          {chosen === undefined
            ? formatList(
                shares.map(
                  ({ rating, count }) =>
                    `${rating === null ? m.labels_unrated() : m.rating_stars({ count: rating })} ${some(count, assets.length)}`,
                ),
              )
            : m.labels_rated({ total: formatCount(assets.length) })}
        </FieldDescription>
      )}
    </Field>
  )
}

function Keyword({
  share: { name, count },
  total,
  ticked,
  onChange,
}: {
  share: KeywordShare
  total: number
  /** Whether all are to have it, `undefined` while it is as it was. */
  ticked: boolean | undefined
  onChange: (on: boolean | undefined) => void
}) {
  const id = useId()
  const partial = count < total
  const told =
    ticked === false
      ? m.labels_removed()
      : !partial
        ? m.labels_every({ total: formatCount(total) })
        : ticked
          ? m.labels_added({ total: formatCount(total) })
          : some(count, total)
  return (
    <Field orientation="horizontal">
      <Checkbox
        id={id}
        aria-describedby={`${id}-told`}
        checked={ticked ?? !partial}
        indeterminate={ticked === undefined && partial}
        // After all and none, what only some have can stay with those.
        onCheckedChange={(on) => onChange(partial && ticked === false ? undefined : on)}
      />
      <FieldLabel htmlFor={id} className="min-w-0 flex-1 [overflow-wrap:anywhere]">
        {name}
      </FieldLabel>
      {/* A single asset has all of its keywords, which goes without saying. */}
      <span id={`${id}-told`} className="shrink-0 text-muted-foreground">
        {(total > 1 || ticked === false) && told}
      </span>
    </Field>
  )
}

function NewKeywords({
  present,
  added,
  onChange,
}: {
  present: readonly KeywordShare[]
  added: readonly string[]
  onChange: (names: string[]) => void
}) {
  const id = useId()
  const used = useQuery(keywordsQuery).data ?? []
  const options = keywordOptions(used, [...present.map(({ name }) => name), ...added])
  return (
    <Field>
      <FieldLabel htmlFor={id}>{m.labels_add()}</FieldLabel>
      <ChipsField
        id={id}
        options={options}
        chosen={added.map((name) => ({ value: name, label: name }))}
        limit={MAX_KEYWORDS}
        placeholder={m.smart_add()}
        more={m.smart_add()}
        empty={m.keywords_empty()}
        create={(typed) => {
          const name = keywordOf(typed)
          if (name === undefined || options.some(({ label }) => isSameKeyword(label, name))) return undefined
          return { value: name, label: name }
        }}
        removeLabel={(name) => m.keyword_remove({ name })}
        onChange={onChange}
      />
    </Field>
  )
}

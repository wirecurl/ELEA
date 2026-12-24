import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { type FormEvent, lazy, Suspense, useDeferredValue, useId, useState } from 'react'

import { LoadError } from '@/components/load-error'
import { Button } from '@/components/ui/button'
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
} from '@/components/ui/combobox'
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Field, FieldLabel } from '@/components/ui/field'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { assetQuery, placeSearchQuery } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { Asset, Coordinates, Place } from '@/lib/api/schema.gen'
import { formatCoordinates, formatCount, formatPlace } from '@/lib/format'
import { m } from '@/paraglide/messages'

import { BeforeAfter } from './before-after'
import { keepOnEscape } from './keep-on-escape'
import { type Correct, useCorrection } from './use-correction'

// Leaflet and its styles load with the map.
const PinMap = lazy(() => import('./pin-map'))

/** Corrects where the assets `ids` were taken: a place found by its name, a pin on the map, or nowhere. */
export function LocationDialog({
  open,
  onOpenChange,
  ids,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  ids: readonly string[]
}) {
  const { pending, correct } = useCorrection()
  const send: Correct = async (...correction) => {
    const changed = await correct(...correction)
    if (changed) onOpenChange(false)
    return changed
  }
  const [only] = ids
  const single = ids.length === 1
  const asset = useQuery({ ...assetQuery(only ?? ''), enabled: open && single })
  let content = null
  if (open && single && asset.isError) {
    content = <LoadError error={asset.error} onRetry={() => void asset.refetch()} />
  } else if (open && (!single || asset.data)) {
    content = <LocationForm ids={ids} asset={single ? asset.data : undefined} pending={pending} onSend={send} />
  } else if (open) {
    content = <Skeleton role="status" aria-label={m.ui_loading()} className="h-72" />
  }
  return (
    <Dialog open={open} onOpenChange={(next) => pending || onOpenChange(next)}>
      <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>{m.correct_location_title()}</DialogTitle>
          <DialogDescription>
            {single
              ? m.correct_location_description()
              : m.correct_location_description_many({ count: ids.length, shown: formatCount(ids.length) })}
          </DialogDescription>
        </DialogHeader>
        {content}
      </DialogContent>
    </Dialog>
  )
}

const describe = ({ latitude, longitude }: Coordinates, place: Place | null | undefined) =>
  [place && formatPlace(place), formatCoordinates(latitude, longitude)].filter(Boolean).join(' · ')

function LocationForm({
  ids,
  asset,
  pending,
  onSend,
}: {
  ids: readonly string[]
  /** The asset when it is only one, with where it was taken so far. */
  asset: Asset | undefined
  pending: boolean
  onSend: Correct
}) {
  const [pin, setPin] = useState<{ at: Coordinates; place?: Place }>()
  const [found, setFound] = useState<Coordinates>()

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    if (!pin) return
    const { latitude, longitude } = pin.at
    void onSend(
      ids,
      (assetIds) => ({ type: 'setLocation', assetIds, latitude, longitude }),
      (count) => m.correct_location_done({ count, shown: formatCount(count) }),
    )
  }
  const correction = asset?.locationCorrection

  return (
    <form noValidate onSubmit={submit} className="flex min-w-0 flex-col gap-4">
      <PlaceSearch
        place={pin?.place}
        onChoose={(place) => {
          const at = { latitude: place.latitude, longitude: place.longitude }
          setPin({ at, place })
          setFound(at)
        }}
      />
      <Suspense fallback={<Skeleton role="status" aria-label={m.ui_loading()} className="h-64 rounded-2xl" />}>
        <PinMap pin={pin?.at ?? asset?.location ?? undefined} found={found} onPin={(at) => setPin({ at })} />
      </Suspense>
      {pin && (
        <BeforeAfter
          outcomes={[
            {
              term: m.correction_preview(),
              before: !asset
                ? m.correct_location_mixed()
                : asset.location
                  ? describe(asset.location, asset.place)
                  : m.correct_location_none(),
              after: describe(pin.at, pin.place),
            },
          ]}
        />
      )}
      {correction && (
        <p className="text-muted-foreground">
          {correction.original
            ? m.correction_file({ value: describe(correction.original, undefined) })
            : m.correct_location_file_none()}
        </p>
      )}
      {(!asset || correction || asset.location) && (
        <div className="flex flex-wrap gap-2">
          {(!asset || correction) && (
            <Button
              variant="secondary"
              size="sm"
              disabled={pending}
              onClick={() =>
                void onSend(ids, (assetIds) => ({ type: 'resetLocation', assetIds }), m.correct_location_reset_done())
              }
            >
              {asset ? m.correction_reset() : m.correct_location_reset_many()}
            </Button>
          )}
          {(!asset || asset.location) && (
            <Button
              variant="secondary"
              size="sm"
              disabled={pending}
              onClick={() =>
                void onSend(
                  ids,
                  (assetIds) => ({ type: 'removeLocation', assetIds }),
                  (count) => m.correct_location_removed({ count, shown: formatCount(count) }),
                )
              }
            >
              {asset ? m.correct_location_remove() : m.correct_location_remove_many()}
            </Button>
          )}
        </div>
      )}
      <DialogFooter>
        <DialogClose render={<Button variant="outline" disabled={pending} />}>{m.ui_cancel()}</DialogClose>
        <Button type="submit" disabled={pending || !pin}>
          {pending && <Spinner data-icon="inline-start" />}
          {m.ui_save()}
        </Button>
      </DialogFooter>
    </form>
  )
}

interface PlaceOption {
  value: number
  label: string
  place: Place
}

const optionOf = (place: Place): PlaceOption => ({ value: place.id, label: formatPlace(place), place })

/** Finds a place by its name in the server's offline dataset. */
function PlaceSearch({ place, onChoose }: { place: Place | undefined; onChoose: (place: Place) => void }) {
  const id = useId()
  const [text, setText] = useState('')
  const name = useDeferredValue(text.trim())
  const typed = place === undefined || name !== formatPlace(place)
  const places = useQuery({
    ...placeSearchQuery(name),
    enabled: name !== '' && typed,
    placeholderData: keepPreviousData,
  })
  const options = name === '' ? [] : (places.data ?? []).map(optionOf)
  return (
    <Field>
      <FieldLabel htmlFor={id}>{m.correct_location_search()}</FieldLabel>
      <Combobox
        items={options}
        // The server has already searched.
        filter={null}
        value={place ? optionOf(place) : null}
        isItemEqualToValue={(item, value) => item?.value === value?.value}
        inputValue={text}
        onInputValueChange={setText}
        onValueChange={(option: PlaceOption | null) => option && onChoose(option.place)}
      >
        <ComboboxInput
          id={id}
          maxLength={100}
          placeholder={m.correct_location_search_hint()}
          showTrigger={false}
          className="w-full"
          onKeyDown={keepOnEscape}
        />
        <ComboboxContent>
          <ComboboxEmpty>
            {name === ''
              ? m.correct_location_type()
              : places.isPending
                ? m.ui_loading()
                : places.isError
                  ? errorMessage(places.error)
                  : m.correct_location_empty()}
          </ComboboxEmpty>
          <ComboboxList>
            {(option: PlaceOption) => (
              <ComboboxItem key={option.value} value={option}>
                {option.label}
              </ComboboxItem>
            )}
          </ComboboxList>
        </ComboboxContent>
      </Combobox>
    </Field>
  )
}

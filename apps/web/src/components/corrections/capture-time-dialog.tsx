import { useQuery } from '@tanstack/react-query'
import { type FormEvent, useId, useMemo, useState } from 'react'

import { DatePicker } from '@/components/date-picker'
import { NumberField } from '@/components/number-field'
import { TextField } from '@/components/text-field'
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
import { Field, FieldError, FieldLabel } from '@/components/ui/field'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Spinner } from '@/components/ui/spinner'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { assetQuery } from '@/lib/api/endpoints'
import {
  type CaptureChange,
  captureCommand,
  capturesOf,
  changed,
  type Dated,
  dayOf,
  FIRST_YEAR,
  formatTimeOfDay,
  isDated,
  matchesOffset,
  type Moment,
  type OffsetOption,
  offsetOptions,
  parseTimeOfDay,
  sharedOffset,
  timeOf,
} from '@/lib/capture-time'
import { formatCount, formatMoment } from '@/lib/format'
import { m } from '@/paraglide/messages'

import { BeforeAfter, type Outcome } from './before-after'
import { keepOnEscape } from './keep-on-escape'
import { type Correct, useCorrection } from './use-correction'

type Mode = CaptureChange['type']

const MODES: { value: Mode; label: () => string }[] = [
  { value: 'shift', label: m.correct_time_shift },
  { value: 'set', label: m.correct_time_set },
  { value: 'offset', label: m.correct_time_offset },
]

const DIRECTIONS = [
  { value: 'later', label: m.correct_time_later },
  { value: 'earlier', label: m.correct_time_earlier },
] as const

/** Corrects the capture times of `assets`: one for all, a shift that keeps their distances, or the time zone alone. */
export function CaptureTimeDialog({
  open,
  onOpenChange,
  assets,
  onDone,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  assets: readonly Dated[]
  onDone: () => void
}) {
  const { pending, correct } = useCorrection()
  const send: Correct = async (...correction) => {
    const changed = await correct(...correction)
    if (changed) {
      onOpenChange(false)
      onDone()
    }
    return changed
  }
  return (
    <Dialog open={open} onOpenChange={(next) => pending || onOpenChange(next)}>
      <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto sm:max-w-lg">
        {open && <CaptureTimeForm assets={assets} pending={pending} onSend={send} />}
      </DialogContent>
    </Dialog>
  )
}

function CaptureTimeForm({ assets, pending, onSend }: { assets: readonly Dated[]; pending: boolean; onSend: Correct }) {
  const single = assets.length === 1
  const dated = assets.filter(isDated)
  const captures = capturesOf(dated)
  const [first, last] = [captures[0], captures.at(-1)]
  const [now] = useState(() => Date.now())
  const [mode, setMode] = useState<Mode>(single || dated.length === 0 ? 'set' : 'shift')
  const [draft, setDraft] = useState<MomentDraft>(() => ({
    day: first && dayOf(first.local),
    // A scan's day may be known when its time is not.
    time: formatTimeOfDay(first ? timeOf(first.local) : '12:00:00'),
    offsetSeconds: sharedOffset(captures),
  }))
  const [shift, setShift] = useState({ direction: 'later', days: 0, hours: 0, minutes: 0 })
  const [offsetSeconds, setOffset] = useState(sharedOffset(captures))
  const [asked, setAsked] = useState(false)

  const time = parseTimeOfDay(draft.time)
  const change = ((): CaptureChange | undefined => {
    if (mode === 'set') {
      if (draft.day === undefined || time === undefined) return undefined
      // The fraction of a second orders the photos of one second, so it stays while the time does.
      const fraction = single && first && timeOf(first.local) === time ? first.local.slice(19) : '.000000000'
      return { type: 'set', moment: { local: `${draft.day}T${time}${fraction}`, offsetSeconds: draft.offsetSeconds } }
    }
    if (mode === 'offset') return offsetSeconds === null ? undefined : { type: 'offset', offsetSeconds }
    const seconds = ((shift.days * 24 + shift.hours) * 60 + shift.minutes) * 60
    return seconds === 0 ? undefined : { type: 'shift', seconds: shift.direction === 'earlier' ? -seconds : seconds }
  })()

  const affected = mode === 'set' ? assets : dated
  const results = change && affected.map((asset) => changed(asset.capture, change, now))
  const refused = change !== undefined && results?.includes(undefined)
  const same = (capture: Dated['capture'], moment: Moment | undefined) =>
    capture?.local === moment?.local && (capture?.offsetSeconds ?? null) === moment?.offsetSeconds
  const unchanged = affected.every((asset, index) => same(asset.capture, results?.[index]))

  const outcomes: Outcome[] = []
  if (change && !refused) {
    const outcome = (term: string, capture: Dated['capture']) => {
      const after = changed(capture, change, now)
      if (!after) return
      outcomes.push({
        term,
        before: capture ? formatMoment(capture.local, capture.offsetSeconds) : m.correct_time_none(),
        after: formatMoment(after.local, after.offsetSeconds),
      })
    }
    if (captures.length < 2) outcome(m.correction_preview(), first)
    else {
      outcome(m.correct_time_first(), first)
      outcome(m.correct_time_last(), last)
    }
  }

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setAsked(true)
    if (!change || refused || unchanged) return
    void onSend(
      affected.map((asset) => asset.id),
      (assetIds) => captureCommand(change, assetIds),
      m.correct_time_done({ count: affected.length, shown: formatCount(affected.length) }),
    )
  }
  const undated = assets.length - dated.length

  return (
    <form noValidate onSubmit={submit} className="flex min-w-0 flex-col gap-6">
      <DialogHeader>
        <DialogTitle>{m.correct_time_title()}</DialogTitle>
        <DialogDescription>
          {single
            ? m.correct_time_description()
            : m.correct_time_description_many({ count: assets.length, shown: formatCount(assets.length) })}
        </DialogDescription>
      </DialogHeader>
      {single ? (
        <MomentFields draft={draft} onChange={setDraft} asked={asked} now={now} />
      ) : (
        <Tabs value={mode} onValueChange={(value: Mode) => setMode(value)} className="gap-5">
          <TabsList className="w-full">
            {MODES.map(({ value, label }) => (
              <TabsTrigger key={value} value={value} disabled={value !== 'set' && dated.length === 0}>
                {label()}
              </TabsTrigger>
            ))}
          </TabsList>
          <TabsContent value="shift" className="flex flex-col gap-4">
            <p className="text-muted-foreground">{m.correct_time_shift_hint()}</p>
            <ShiftFields shift={shift} onChange={setShift} />
          </TabsContent>
          <TabsContent value="set" className="flex flex-col gap-4">
            <p className="text-muted-foreground">{m.correct_time_set_hint()}</p>
            <MomentFields draft={draft} onChange={setDraft} asked={asked} now={now} />
          </TabsContent>
          <TabsContent value="offset" className="flex flex-col gap-4">
            <p className="text-muted-foreground">{m.correct_time_offset_hint()}</p>
            <OffsetField day={first && dayOf(first.local)} offsetSeconds={offsetSeconds} onChange={setOffset} />
          </TabsContent>
          {mode !== 'set' && undated > 0 && (
            <p className="text-muted-foreground">
              {m.correct_time_undated({ count: undated, shown: formatCount(undated) })}
            </p>
          )}
        </Tabs>
      )}
      {outcomes.length > 0 && !unchanged && <BeforeAfter outcomes={outcomes} />}
      {refused && <FieldError>{m.error_invalid_capture_time()}</FieldError>}
      <FileTime
        asset={single ? assets[0] : undefined}
        pending={pending}
        onReset={() =>
          void onSend(
            assets.map((asset) => asset.id),
            (assetIds) => ({ type: 'resetCaptureTime', assetIds }),
            m.correct_time_reset_done(),
          )
        }
      />
      <DialogFooter>
        <DialogClose render={<Button variant="outline" disabled={pending} />}>{m.ui_cancel()}</DialogClose>
        <Button type="submit" disabled={pending || refused || (change !== undefined ? unchanged : mode !== 'set')}>
          {pending && <Spinner data-icon="inline-start" />}
          {m.ui_save()}
        </Button>
      </DialogFooter>
    </form>
  )
}

/** The way back to what the files say; for one asset only once it was corrected, with the value it returns to. */
function FileTime({ asset, pending, onReset }: { asset: Dated | undefined; pending: boolean; onReset: () => void }) {
  const detail = useQuery({ ...assetQuery(asset?.id ?? ''), enabled: asset !== undefined })
  const correction = detail.data?.captureCorrection
  if (asset && !correction) return null
  const original = correction?.original
  return (
    <div className="flex flex-wrap items-center justify-between gap-2">
      {asset && (
        <p className="text-muted-foreground">
          {original
            ? m.correction_file({ value: formatMoment(original.local, original.offsetSeconds) })
            : m.correct_time_file_none()}
        </p>
      )}
      <Button variant="secondary" size="sm" disabled={pending} onClick={onReset}>
        {asset ? m.correction_reset() : m.correct_time_reset_many()}
      </Button>
    </div>
  )
}

interface MomentDraft {
  day: string | undefined
  /** As typed. */
  time: string
  offsetSeconds: number | null
}

function MomentFields({
  draft,
  onChange,
  asked,
  now,
}: {
  draft: MomentDraft
  onChange: (draft: MomentDraft) => void
  /** Whether saving was tried, after which what is missing shows. */
  asked: boolean
  now: number
}) {
  const id = useId()
  const [left, setLeft] = useState(false)
  const time = parseTimeOfDay(draft.time)
  const dayError = asked && draft.day === undefined ? m.correct_time_day_missing() : undefined
  const today = new Date(now)
  return (
    <div className="flex flex-col gap-4">
      <div className="grid grid-cols-[1fr_8rem] items-start gap-3">
        <Field data-invalid={dayError !== undefined}>
          <FieldLabel id={`${id}-label`} htmlFor={id}>
            {m.correct_time_day()}
          </FieldLabel>
          <DatePicker
            id={id}
            labelId={`${id}-label`}
            day={draft.day}
            earliest={new Date(FIRST_YEAR, 0, 1)}
            latest={new Date(today.getFullYear(), today.getMonth(), today.getDate() + 1)}
            invalid={dayError !== undefined}
            describedBy={dayError && `${id}-error`}
            className="w-full min-w-0 justify-start font-normal"
            onChange={(day) => onChange({ ...draft, day })}
          />
          {dayError !== undefined && <FieldError id={`${id}-error`}>{dayError}</FieldError>}
        </Field>
        <TextField
          label={m.correct_time_time()}
          value={draft.time}
          autoComplete="off"
          error={(left || asked) && time === undefined ? m.correct_time_time_invalid() : undefined}
          onChange={(event) => {
            setLeft(false)
            onChange({ ...draft, time: event.target.value })
          }}
          onBlur={() => {
            setLeft(true)
            if (time !== undefined) onChange({ ...draft, time: formatTimeOfDay(time) })
          }}
        />
      </div>
      <OffsetField
        day={draft.day}
        offsetSeconds={draft.offsetSeconds}
        clearable
        onChange={(offsetSeconds) => onChange({ ...draft, offsetSeconds })}
      />
    </div>
  )
}

/** The time zone as an offset from UTC. `clearable` lets it be unknown. */
function OffsetField({
  day,
  offsetSeconds,
  clearable = false,
  onChange,
}: {
  /** The day the zones are named for; today without one. */
  day: string | undefined
  offsetSeconds: number | null
  clearable?: boolean
  onChange: (offsetSeconds: number | null) => void
}) {
  const id = useId()
  const [today] = useState(() => new Date().toISOString().slice(0, 10))
  const [initial] = useState(offsetSeconds)
  const options = useMemo(() => offsetOptions(day ?? today, initial), [day, today, initial])
  return (
    <Field>
      <FieldLabel htmlFor={id}>{m.correct_time_zone()}</FieldLabel>
      <Combobox
        items={options}
        filter={matchesOffset}
        value={options.find((option) => option.value === offsetSeconds) ?? null}
        isItemEqualToValue={(item, value) => item?.value === value?.value}
        onValueChange={(option: OffsetOption | null) => onChange(option?.value ?? null)}
      >
        <ComboboxInput
          id={id}
          placeholder={m.correct_time_zone_unknown()}
          showClear={clearable}
          className="w-full"
          onKeyDown={keepOnEscape}
        />
        <ComboboxContent>
          <ComboboxEmpty>{m.correct_time_zone_empty()}</ComboboxEmpty>
          <ComboboxList>
            {(option: OffsetOption) => (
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

interface Shift {
  direction: string
  days: number
  hours: number
  minutes: number
}

/** More than any capture time can move. */
const MAX_DAYS = 99_999

function ShiftFields({ shift, onChange }: { shift: Shift; onChange: (shift: Shift) => void }) {
  const id = useId()
  const directions = DIRECTIONS.map(({ value, label }) => ({ value: String(value), label: label() }))
  const part = (key: 'days' | 'hours' | 'minutes', label: string, max: number) => (
    <NumberField
      label={label}
      value={shift[key]}
      min={0}
      max={max}
      format={{ maximumFractionDigits: 0, useGrouping: false }}
      onValueChange={(value) => onChange({ ...shift, [key]: value ?? 0 })}
    />
  )
  return (
    <div className="grid grid-cols-3 gap-3 sm:grid-cols-[1.4fr_1fr_1fr_1fr]">
      <Field className="max-sm:col-span-3">
        <FieldLabel htmlFor={id}>{m.correct_time_direction()}</FieldLabel>
        <Select
          items={directions}
          value={shift.direction}
          onValueChange={(direction) => direction !== null && onChange({ ...shift, direction })}
        >
          <SelectTrigger id={id} className="w-full">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {directions.map(({ value, label }) => (
              <SelectItem key={value} value={value}>
                {label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </Field>
      {part('days', m.correct_time_days(), MAX_DAYS)}
      {part('hours', m.correct_time_hours(), 23)}
      {part('minutes', m.correct_time_minutes(), 59)}
    </div>
  )
}

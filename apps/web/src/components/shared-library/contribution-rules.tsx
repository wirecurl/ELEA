import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { CalendarIcon, PlusIcon, Trash2Icon } from 'lucide-react'
import { type FormEvent, useId, useRef, useState } from 'react'
import { de, enUS } from 'react-day-picker/locale'
import { toast } from 'sonner'

import { IconButton } from '@/components/icon-button'
import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Button } from '@/components/ui/button'
import { Calendar } from '@/components/ui/calendar'
import { Empty, EmptyContent, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { Field, FieldError, FieldLabel } from '@/components/ui/field'
import { Item, ItemGroup } from '@/components/ui/item'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import { contributionRulesQuery, replaceContributionRules } from '@/lib/api/endpoints'
import type { ContributionRule } from '@/lib/api/schema.gen'
import { formatDay } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

/** The server keeps at most this many rules per user. */
export const MAX_RULES = 16

type Since = 'always' | 'date'

interface Draft {
  key: number
  since: Since
  /** `YYYY-MM-DD`; kept while "everything" is chosen, so switching back does not lose it. */
  startDate: string | undefined
  cameraOnly: boolean
}

let nextKey = 0
const draftOf = (rule: ContributionRule): Draft => ({
  key: nextKey++,
  since: rule.startDate ? 'date' : 'always',
  startDate: rule.startDate ?? undefined,
  cameraOnly: rule.cameraOnly,
})
const ruleOf = (draft: Draft): ContributionRule => ({
  cameraOnly: draft.cameraOnly,
  startDate: draft.since === 'date' ? draft.startDate : null,
})
const same = (a: readonly ContributionRule[], b: readonly ContributionRule[]) =>
  a.length === b.length &&
  a.every(
    (rule, index) =>
      rule.cameraOnly === b[index]?.cameraOnly && (rule.startDate ?? null) === (b[index]?.startDate ?? null),
  )

/** The calendar works in local days; the API in `YYYY-MM-DD`. */
const dayOf = (date: Date) =>
  `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`
function dateOf(day: string): Date {
  const [year = 1970, month = 1, date = 1] = day.split('-').map(Number)
  return new Date(year, month - 1, date)
}

/** The user's rules for contributing new assets to the shared library as they arrive. */
export function ContributionRules() {
  const rules = useQuery(contributionRulesQuery)
  if (rules.isSuccess) return <RulesForm key={JSON.stringify(rules.data.rules)} saved={rules.data.rules} />
  return (
    <Section title={m.rules_title()} description={m.rules_description()}>
      {rules.isError ? (
        <LoadError error={rules.error} onRetry={() => void rules.refetch()} />
      ) : (
        <Skeleton className="h-32" />
      )}
    </Section>
  )
}

function RulesForm({ saved }: { saved: readonly ContributionRule[] }) {
  const queryClient = useQueryClient()
  const [drafts, setDrafts] = useState(() => saved.map(draftOf))
  const [checked, setChecked] = useState(false)
  const rules = drafts.map(ruleOf)
  const missingDate = (draft: Draft) => draft.since === 'date' && draft.startDate === undefined
  // A rule still waiting for its day is a change even though it reads like "everything".
  const changed = !same(rules, saved) || drafts.some(missingDate)

  const save = useMutation({
    mutationFn: () => replaceContributionRules({ rules }),
    onSuccess: (answer) => {
      queryClient.setQueryData(contributionRulesQuery.queryKey, answer)
      toast.success(m.rules_saved())
    },
    onError: toastError,
  })

  const update = (key: number, change: Partial<Draft>) =>
    setDrafts((current) => current.map((draft) => (draft.key === key ? { ...draft, ...change } : draft)))
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setChecked(true)
    if (!drafts.some(missingDate)) save.mutate()
  }

  const add = () =>
    setDrafts((current) => [...current, { key: nextKey++, since: 'always', startDate: undefined, cameraOnly: false }])

  return (
    <Section
      title={m.rules_title()}
      description={m.rules_description()}
      action={
        <IconButton label={m.rules_add()} disabled={drafts.length >= MAX_RULES} onClick={add}>
          <PlusIcon />
        </IconButton>
      }
    >
      <form noValidate onSubmit={submit} className="flex flex-col gap-4">
        {drafts.length === 0 ? (
          <Empty className="border border-dashed p-6">
            <EmptyHeader>
              <EmptyTitle className="text-sm font-normal text-muted-foreground">{m.rules_none()}</EmptyTitle>
            </EmptyHeader>
            {/* Once rules were taken out, saving that is what comes next. */}
            {!changed && (
              <EmptyContent>
                <Button onClick={add}>{m.rules_add()}</Button>
              </EmptyContent>
            )}
          </Empty>
        ) : (
          <ItemGroup>
            {drafts.map((draft, index) => (
              <RuleRow
                key={draft.key}
                draft={draft}
                number={index + 1}
                error={checked && missingDate(draft) ? m.rules_date_missing() : undefined}
                onChange={(change) => update(draft.key, change)}
                onRemove={() => setDrafts((current) => current.filter((entry) => entry.key !== draft.key))}
              />
            ))}
          </ItemGroup>
        )}
        {(drafts.length > 0 || changed) && (
          <div className="flex flex-wrap items-center gap-2">
            {drafts.length >= MAX_RULES && (
              <span className="text-sm text-muted-foreground">{m.rules_limit({ max: String(MAX_RULES) })}</span>
            )}
            <div className="flex-1" />
            {changed && (
              <Button
                type="button"
                variant="outline"
                size="sm"
                disabled={save.isPending}
                onClick={() => {
                  setDrafts(saved.map(draftOf))
                  setChecked(false)
                }}
              >
                {m.rules_discard()}
              </Button>
            )}
            <Button type="submit" size="sm" disabled={!changed || save.isPending}>
              {save.isPending && <Spinner data-icon="inline-start" />}
              {m.ui_save()}
            </Button>
          </div>
        )}
      </form>
    </Section>
  )
}

function RuleRow({
  draft,
  number,
  error,
  onChange,
  onRemove,
}: {
  draft: Draft
  number: number
  error: string | undefined
  onChange: (change: Partial<Draft>) => void
  onRemove: () => void
}) {
  const id = useId()
  const [picking, setPicking] = useState(false)
  const calendar = useRef<HTMLDivElement>(null)
  const sinceOptions: { value: Since; label: string }[] = [
    { value: 'always', label: m.rules_since_always() },
    { value: 'date', label: m.rules_since_date() },
  ]
  return (
    <Item
      role="listitem"
      variant="outline"
      aria-label={m.rules_rule({ number: String(number) })}
      className="flex-wrap items-end gap-x-4 gap-y-3"
    >
      <Field className="w-auto">
        <FieldLabel htmlFor={`${id}-since`}>{m.rules_since()}</FieldLabel>
        <Select
          items={sinceOptions}
          value={draft.since}
          onValueChange={(value) => value !== null && onChange({ since: value })}
        >
          <SelectTrigger id={`${id}-since`} className="w-44">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {sinceOptions.map((option) => (
              <SelectItem key={option.value} value={option.value}>
                {option.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </Field>
      {draft.since === 'date' && (
        <Field data-invalid={error !== undefined} className="w-auto">
          <FieldLabel htmlFor={`${id}-date`}>{m.rules_start_date()}</FieldLabel>
          <Popover open={picking} onOpenChange={setPicking}>
            <PopoverTrigger
              render={
                <Button
                  id={`${id}-date`}
                  variant="outline"
                  aria-invalid={error !== undefined}
                  aria-describedby={error !== undefined ? `${id}-error` : undefined}
                  className="w-52 justify-start font-normal"
                />
              }
            >
              <CalendarIcon data-icon="inline-start" />
              {draft.startDate ? (
                formatDay(draft.startDate)
              ) : (
                <span className="text-muted-foreground">{m.rules_pick_date()}</span>
              )}
            </PopoverTrigger>
            <PopoverContent
              ref={calendar}
              className="w-auto p-0"
              align="start"
              // The chosen day, else today, so the arrow keys start where the user expects.
              initialFocus={() =>
                calendar.current?.querySelector<HTMLElement>('[data-selected=true] button') ??
                calendar.current?.querySelector<HTMLElement>('[data-today=true] button') ??
                true
              }
            >
              <Calendar
                mode="single"
                locale={getLocale() === 'de' ? de : enUS}
                selected={draft.startDate ? dateOf(draft.startDate) : undefined}
                defaultMonth={draft.startDate ? dateOf(draft.startDate) : undefined}
                onSelect={(date) => {
                  if (!date) return
                  onChange({ startDate: dayOf(date) })
                  setPicking(false)
                }}
              />
            </PopoverContent>
          </Popover>
          {error !== undefined && <FieldError id={`${id}-error`}>{error}</FieldError>}
        </Field>
      )}
      <Field orientation="horizontal" className="w-auto self-center sm:self-end sm:pb-2">
        <Switch
          id={`${id}-camera`}
          checked={draft.cameraOnly}
          onCheckedChange={(cameraOnly) => onChange({ cameraOnly })}
        />
        <FieldLabel htmlFor={`${id}-camera`}>{m.rules_camera_only()}</FieldLabel>
      </Field>
      <div className="flex-1" />
      <IconButton label={m.rules_remove({ number: String(number) })} onClick={onRemove}>
        <Trash2Icon />
      </IconButton>
    </Item>
  )
}

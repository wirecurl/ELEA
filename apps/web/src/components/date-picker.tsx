import { cn } from 'cn'
import { CalendarIcon } from 'lucide-react'
import { useRef, useState } from 'react'
import { type MonthCaptionProps, useDayPicker } from 'react-day-picker'
import { de, enUS } from 'react-day-picker/locale'

import { Button } from '@/components/ui/button'
import { Calendar } from '@/components/ui/calendar'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { dateOfDay, localDay } from '@/lib/album-links'
import { formatDay } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

/**
 * A button with the chosen day, which opens a calendar to choose another. Days are `YYYY-MM-DD`. With both `earliest`
 * and `latest`, the calendar's month and year are chosen from lists.
 */
export function DatePicker({
  id,
  labelId,
  day,
  earliest,
  latest,
  invalid,
  describedBy,
  className,
  onChange,
}: {
  id: string
  /** Its label's id; the button is named by it and the day. */
  labelId: string
  day: string | undefined
  earliest?: Date
  latest?: Date
  invalid: boolean
  describedBy?: string
  className?: string
  onChange: (day: string) => void
}) {
  const [picking, setPicking] = useState(false)
  const calendar = useRef<HTMLDivElement>(null)
  return (
    <Popover open={picking} onOpenChange={setPicking}>
      <PopoverTrigger
        render={
          <Button
            id={id}
            variant="outline"
            aria-labelledby={`${labelId} ${id}-day`}
            aria-invalid={invalid}
            aria-describedby={describedBy}
            className={className}
          />
        }
      >
        <CalendarIcon data-icon="inline-start" />
        <span id={`${id}-day`} className={cn(day === undefined && 'text-muted-foreground')}>
          {day === undefined ? m.rules_pick_date() : formatDay(day)}
        </span>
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
          selected={day ? dateOfDay(day) : undefined}
          defaultMonth={day ? dateOfDay(day) : undefined}
          startMonth={earliest}
          endMonth={latest}
          disabled={[...(earliest ? [{ before: earliest }] : []), ...(latest ? [{ after: latest }] : [])]}
          components={earliest && latest ? { MonthCaption: MonthAndYear } : undefined}
          onSelect={(date) => {
            if (!date) return
            onChange(localDay(date))
            setPicking(false)
          }}
        />
      </PopoverContent>
    </Popover>
  )
}

const rangeOf = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, index) => from + index)

/** The month and the year above the days, each chosen from a list. */
function MonthAndYear({ calendarMonth, className }: MonthCaptionProps) {
  const { goToMonth, dayPickerProps } = useDayPicker()
  const [year, month] = [calendarMonth.date.getFullYear(), calendarMonth.date.getMonth()]
  const { startMonth = calendarMonth.date, endMonth = calendarMonth.date } = dayPickerProps
  const monthName = new Intl.DateTimeFormat(getLocale(), { month: 'long' })
  const months = rangeOf(0, 11).map((value) => ({ value, label: monthName.format(new Date(2000, value)) }))
  const years = rangeOf(startMonth.getFullYear(), endMonth.getFullYear())
    .reverse()
    .map((value) => ({ value, label: String(value) }))
  // The calendar itself does not leave the months it has.
  const go = (toYear: number, toMonth: number) => {
    const target = new Date(toYear, toMonth)
    goToMonth(target < startMonth ? startMonth : target > endMonth ? endMonth : target)
  }
  return (
    <div className={className}>
      <Select items={months} value={month} onValueChange={(next) => next !== null && go(year, next)}>
        <SelectTrigger size="sm" aria-label={m.date_month()} className="relative z-10 border-0 bg-transparent">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {months.map(({ value, label }) => (
            <SelectItem key={value} value={value}>
              {label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <Select items={years} value={year} onValueChange={(next) => next !== null && go(next, month)}>
        <SelectTrigger size="sm" aria-label={m.date_year()} className="relative z-10 border-0 bg-transparent">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {years.map(({ value, label }) => (
            <SelectItem key={value} value={value}>
              {label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </div>
  )
}

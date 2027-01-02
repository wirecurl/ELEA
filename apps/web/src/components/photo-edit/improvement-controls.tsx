import { cn } from 'cn'
import { CircleAlertIcon, SlidersHorizontalIcon } from 'lucide-react'
import type { ReactNode } from 'react'

import { ActionButton } from '@/components/selection/action-button'
import { Button } from '@/components/ui/button'
import { RadioGroup } from '@/components/ui/radio-group'
import type { Mask, PhotoEdit } from '@/lib/api/schema.gen'
import { settledBase } from '@/lib/base'
import { IMPROVEMENT_NAMES, noRoomWords, UNSUITED } from '@/lib/improvement-words'
import {
  type Improved,
  type Improvement,
  improvementIn,
  IMPROVEMENTS,
  type Laying,
  type Unsuited,
  withImprovement,
} from '@/lib/improvements'
import { agreed } from '@/lib/process'
import { m } from '@/paraglide/messages'

import { ChosenStyle } from './chosen-style'
import { EditTile } from './edit-tile'
import { Row } from './subject-state'
import { LAYOUTS, useTilesInView } from './tile-layout'
import type { PreviewSource } from './use-preview-source'
import type { Sought } from './use-sought'

const NONE = 'none'
/** Where nothing tells how strong one would begin. */
const MIDDLE = 60

/** What can be made of a part of a photo, each as a preview of it, and how strong the chosen one is. */
export function ImprovementControls({
  improved,
  label,
  sought,
  choice,
  source,
  edit,
  process,
  disabled,
  onChange,
  onSettle,
  onAdjust,
  onRetry,
  onGone,
}: {
  improved: Improved
  label: string
  sought: Sought
  /** Where there is more than one it can be for. */
  choice?: ReactNode
  source: PreviewSource | undefined
  /** How the photo is shown, and from what a change of it would start. */
  edit: PhotoEdit | undefined
  /** That of a further exposure. */
  process: number | undefined
  disabled: boolean
  /** With `subject` it is one change with those before it of the same subject. */
  onChange: (masks: readonly Mask[], subject?: string) => void
  onSettle: () => void
  /** Goes on with one of the masks. */
  onAdjust: (mask: number) => void
  onRetry: () => void
  /** A button goes that has the focus. */
  onGone: () => void
}) {
  const masks = edit?.masks ?? []
  const laid = improvementIn(masks, improved, edit?.raw)
  const subject = sought.state === 'found' ? sought.subject : laid?.subject

  const starts: readonly { improvement: Improvement; start?: number | Unsuited }[] =
    sought.state === 'found' ? sought.starts : IMPROVEMENTS[improved].map((improvement) => ({ improvement }))
  const reasons = new Set(starts.flatMap(({ start }) => (typeof start === 'string' ? start : [])))
  const isOffered = ({ improvement, start }: (typeof starts)[number]) =>
    improvement === laid?.improvement || typeof start === 'number' || sought.state === 'searching'
  const offered = starts.filter(isOffered)

  const { strip, strength } = useTilesInView(sought.state, laid?.improvement)
  const { grid, tiles } = LAYOUTS.panel
  const made = (next: Laying | undefined) => (subject ? withImprovement(masks, next, subject, edit?.raw) : undefined)
  const layingOf = ({ improvement, start }: (typeof starts)[number]): Laying =>
    improvement === laid?.improvement ? laid : { improvement, strength: typeof start === 'number' ? start : MIDDLE }
  const shown = (result: ReturnType<typeof made>) =>
    edit && typeof result === 'object' ? settledBase(agreed({ ...edit, masks: result }, process)) : undefined
  const lay = (next: Laying | undefined, subject?: string) => {
    const result = made(next)
    if (typeof result === 'object') onChange(result, subject)
  }
  const pick = (value: unknown) => {
    const next = offered.find(({ improvement }) => improvement === value)
    lay(next && layingOf(next))
  }

  const entries = offered.map((entry) => ({ ...entry, result: made(layingOf(entry)) }))
  const blocked = entries.map(({ result }) => result).find((result) => typeof result === 'string')
  const laidStart = starts.find(({ improvement }) => improvement === laid?.improvement)?.start
  const words = [
    ...('words' in sought && sought.state !== 'failed' ? [sought.words] : []),
    ...(blocked ? [noRoomWords(blocked)] : []),
    ...[...reasons].map((reason) => UNSUITED[reason]()),
  ]
  return (
    // As high as the looks with the line above them, so that the photo stays put when one goes from these to those.
    <div className={cn(grid, 'shrink-0 max-lg:min-h-70 lg:grid-cols-4 lg:gap-x-2')}>
      {choice}
      {offered.length > 0 && (
        <RadioGroup
          ref={strip}
          aria-label={label}
          value={laid?.improvement ?? NONE}
          onValueChange={pick}
          disabled={disabled}
          // So that a name on two lines leaves room for the strength on a phone.
          className={cn(tiles, 'max-lg:pb-0')}
        >
          <EditTile
            value={NONE}
            name={m.edit_look_none()}
            order={0}
            source={source}
            edit={laid ? shown(made(undefined)) : edit}
            disabled={false}
          />
          {entries.map(({ improvement, result }, index) => (
            <EditTile
              key={improvement}
              value={improvement}
              name={IMPROVEMENT_NAMES[improvement]()}
              order={index + 1}
              source={source}
              edit={typeof result === 'string' ? edit : shown(result)}
              disabled={typeof result !== 'object'}
              isNameWhole
              onAgain={improvement === laid?.improvement ? () => lay(undefined) : undefined}
            />
          ))}
        </RadioGroup>
      )}
      {laid && (
        <ChosenStyle
          ref={strength}
          name={IMPROVEMENT_NAMES[laid.improvement]()}
          strength={laid.strength}
          neutral={typeof laidStart === 'number' ? laidStart : MIDDLE}
          // At 0 nothing would tell any more which one it is.
          min={1}
          disabled={disabled}
          action={
            <ActionButton
              label={m.edit_improve_adjust()}
              icon={SlidersHorizontalIcon}
              inactive={disabled}
              onClick={() => onAdjust(laid.masks[0])}
            />
          }
          onStrength={(strength) => lay({ improvement: laid.improvement, strength }, 'improvement')}
          onSettle={onSettle}
          className="flex flex-col gap-1 rounded-xl bg-muted/60 p-3 pt-1.5 lg:order-last lg:col-span-full"
        />
      )}
      <div
        aria-live="polite"
        className="text-xs text-pretty text-muted-foreground empty:hidden order-last lg:col-span-full"
      >
        {words.length > 0 && <p>{words.join(' ')}</p>}
        {sought.state === 'failed' && (
          <Row onGone={onGone}>
            <CircleAlertIcon className="mt-0.5 size-4 shrink-0" />
            <div className="flex min-w-0 flex-1 flex-col items-start gap-2">
              <p className="text-pretty text-foreground">{sought.words}</p>
              {sought.mayPass && (
                <Button variant="outline" size="sm" onClick={onRetry}>
                  {m.error_retry()}
                </Button>
              )}
            </div>
          </Row>
        )}
      </div>
    </div>
  )
}

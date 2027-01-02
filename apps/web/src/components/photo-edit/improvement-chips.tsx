import { Link } from '@tanstack/react-router'
import { CloudIcon, ExternalLinkIcon, ImageIcon, type LucideIcon, SquareUserIcon, UsersIcon } from 'lucide-react'

import { Spinner } from '@/components/ui/spinner'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { somebodyName } from '@/lib/improvement-words'
import type { Improved } from '@/lib/improvements'
import { m } from '@/paraglide/messages'

import type { Sought } from './use-sought'

const CHIP =
  'text-muted-foreground max-[24rem]:px-2.5 lg:px-2 lg:has-data-[icon=inline-start]:pl-2 aria-pressed:border-primary aria-pressed:bg-primary/10 aria-pressed:text-foreground dark:aria-pressed:bg-primary/10 aria-pressed:[&_svg]:text-primary'

/** Chooses between the looks of the whole photo and what there is for its sky and for its persons or its subject. */
export function ImprovementChips({
  improved,
  sky,
  somebody,
  onChoose,
}: {
  improved: 'photo' | Improved
  /** What of them is not offered is left out. */
  sky: Sought | undefined
  somebody: { sought: Sought; isOfSubject: boolean } | undefined
  /** Hears of the chosen one, too: pressing it again may be meant to try again. */
  onChoose: (improved: 'photo' | Improved) => void
}) {
  return (
    <ToggleGroup aria-label={m.edit_improve()} variant="outline" value={[improved]}>
      <ToggleGroupItem value="photo" className={CHIP} onClick={() => onChoose('photo')}>
        <ImageIcon data-icon="inline-start" />
        {m.edit_improve_photo()}
      </ToggleGroupItem>
      {sky && <SoughtChip value="sky" sought={sky} icon={CloudIcon} name={m.edit_improve_sky()} onChoose={onChoose} />}
      {somebody && (
        <SoughtChip
          value="subject"
          sought={somebody.sought}
          icon={somebody.isOfSubject ? SquareUserIcon : UsersIcon}
          name={somebodyName(somebody.isOfSubject)}
          onChoose={onChoose}
        />
      )}
    </ToggleGroup>
  )
}

function SoughtChip({
  value,
  sought: { state },
  icon: Icon,
  name,
  onChoose,
}: {
  value: Improved
  sought: Sought
  icon: LucideIcon
  name: string
  onChoose: (improved: Improved) => void
}) {
  return (
    <ToggleGroupItem
      value={value}
      data-none={state === 'none' || undefined}
      className={`${CHIP} data-none:not-aria-pressed:border-dashed`}
      onClick={() => onChoose(value)}
    >
      {state === 'searching' ? <Spinner aria-hidden data-icon="inline-start" /> : <Icon data-icon="inline-start" />}
      {name}
    </ToggleGroupItem>
  )
}

/**
 * Tells those who can change it why there is nothing for a part of the photo. Beside the editor, which keeps what is not
 * saved.
 */
export function SkyHint({ isOff }: { isOff: boolean }) {
  return (
    <p>
      {isOff ? m.edit_improve_off() : m.edit_improve_not_ready()}{' '}
      <Link
        to="/admin/subjects"
        target="_blank"
        className="rounded-sm font-medium text-primary underline-offset-4 outline-none hover:underline focus-visible:ring-3 focus-visible:ring-ring"
      >
        {isOff ? m.edit_improve_turn_on() : m.edit_improve_set_up()}
        <ExternalLinkIcon aria-hidden className="ml-1 inline size-3 align-baseline" />
      </Link>
    </p>
  )
}

import { Link } from '@tanstack/react-router'
import { CloudIcon, ExternalLinkIcon, ImageIcon } from 'lucide-react'

import { Spinner } from '@/components/ui/spinner'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { m } from '@/paraglide/messages'

import type { Sky } from './use-sky'

/** What of the photo is to look better. */
export type Improved = 'photo' | 'sky'

const CHIP =
  'text-muted-foreground max-[23rem]:px-2.5 aria-pressed:border-primary aria-pressed:bg-primary/10 aria-pressed:text-foreground dark:aria-pressed:bg-primary/10 aria-pressed:[&_svg]:text-primary'

/** Chooses between the looks of the whole photo and what there is for its sky. */
export function ImprovementChips({
  improved,
  sky,
  onChoose,
}: {
  improved: Improved
  sky: Sky
  /** Hears of the chosen one, too: pressing it again may be meant to try again. */
  onChoose: (improved: Improved) => void
}) {
  return (
    <ToggleGroup aria-label={m.edit_improve()} variant="outline" value={[improved]}>
      <ToggleGroupItem value="photo" className={CHIP} onClick={() => onChoose('photo')}>
        <ImageIcon data-icon="inline-start" />
        {m.edit_improve_photo()}
      </ToggleGroupItem>
      <ToggleGroupItem
        value="sky"
        data-none={sky.state === 'none' || undefined}
        className={`${CHIP} data-none:not-aria-pressed:border-dashed`}
        onClick={() => onChoose('sky')}
      >
        {sky.state === 'searching' ? (
          <Spinner aria-hidden data-icon="inline-start" />
        ) : (
          <CloudIcon data-icon="inline-start" />
        )}
        {m.edit_improve_sky()}
      </ToggleGroupItem>
    </ToggleGroup>
  )
}

/** Tells those who can change it why there is nothing for the sky. Beside the editor, which keeps what is not saved. */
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

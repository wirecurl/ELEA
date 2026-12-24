import { CheckCheckIcon, XIcon } from 'lucide-react'
import { useContext, useEffect } from 'react'

import { Spinner } from '@/components/ui/spinner'
import { SelectAllContext } from '@/hooks/use-select-all'
import { formatCount } from '@/lib/format'
import { SELECT_ALL_KEY } from '@/lib/selection'
import { ownsKeys } from '@/lib/shortcuts'
import { m } from '@/paraglide/messages'

import { ActionButton } from './action-button'
import { BarFrame } from './bar-frame'

/** Picks all, in the bar of a selection. */
export function SelectAllButton() {
  const all = useContext(SelectAllContext)
  if (!all) return null
  return (
    <ActionButton
      label={m.selection_all()}
      shortcut={SELECT_ALL_KEY}
      icon={CheckCheckIcon}
      inactive={all.done}
      onClick={all.start}
    />
  )
}

/** The bar while the rest of a grid loads to be picked, in place of the one of a selection. */
export function WaitingBar({ loaded, onStop }: { loaded: number; onStop: () => void }) {
  useEffect(() => {
    const listener = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.key !== 'Escape' || ownsKeys(event.target)) return
      event.preventDefault()
      onStop()
    }
    document.addEventListener('keydown', listener)
    return () => document.removeEventListener('keydown', listener)
  }, [onStop])
  return (
    <BarFrame>
      <ActionButton label={m.ui_cancel()} shortcut="Escape" icon={XIcon} onClick={onStop} />
      <Spinner aria-hidden className="mx-1 shrink-0" />
      <span className="min-w-0 truncate pr-4 text-sm font-medium tabular-nums">
        <span role="status">{m.selection_all_waiting()}</span>{' '}
        <span className="font-normal text-muted-foreground">
          {m.selection_all_loaded({ shown: formatCount(loaded) })}
        </span>
      </span>
    </BarFrame>
  )
}

import { EyeIcon, EyeOffIcon, PencilIcon, PencilOffIcon, PlayIcon } from 'lucide-react'
import { type ReactNode, useState } from 'react'
import { toast } from 'sonner'

import { NameDialog } from '@/components/name-dialog'
import { usePinEntries } from '@/components/pins/use-pin-entries'
import { useSlideshow } from '@/components/slideshow/use-slideshow'
import type { TimelineScope, Trip } from '@/lib/api/schema.gen'
import { useCommand } from '@/lib/commands/use-command'
import type { ActionEntry } from '@/lib/entries'
import { m } from '@/paraglide/messages'

/** What can be done with a trip, as the entries of its menus; `dialogs` must stay rendered while they are open. */
export function useTripActions(
  { id: tripId, name = null, hidden }: Trip,
  scope: TimelineScope,
): { entries: ActionEntry[]; dialogs: ReactNode } {
  const command = useCommand()
  const pinEntries = usePinEntries()
  const [naming, setNaming] = useState(false)
  const slideshow = useSlideshow({ timeline: { view: 'library', scope, trip: tripId } })

  const entries: ActionEntry[] = [
    { key: 'slideshow', label: m.slideshow(), icon: PlayIcon, run: () => slideshow.start() },
    // A hidden trip is not shown among the pins either.
    ...(hidden ? [] : pinEntries({ kind: 'trip', tripId })),
    {
      key: 'name',
      label: name === null ? m.trip_add_name() : m.trip_rename(),
      icon: PencilIcon,
      run: () => setNaming(true),
    },
    ...(name === null
      ? []
      : [
          {
            key: 'unname',
            label: m.trip_remove_name(),
            icon: PencilOffIcon,
            run: () =>
              command.mutate(
                { type: 'renameTrip', tripId, name: null },
                { onSuccess: () => toast.success(m.trip_name_removed()) },
              ),
          },
        ]),
    {
      key: 'hide',
      label: hidden ? m.trip_show() : m.trip_hide(),
      icon: hidden ? EyeIcon : EyeOffIcon,
      run: () =>
        command.mutate(
          { type: 'setTripHidden', tripId, hidden: !hidden },
          { onSuccess: () => toast.success(hidden ? m.trip_shown() : m.trip_hidden()) },
        ),
    },
  ]
  const dialogs = (
    <>
      {slideshow.dialog}
      <NameDialog
        open={naming}
        onOpenChange={setNaming}
        title={m.trip_name_title()}
        submit={m.ui_save()}
        initial={name ?? ''}
        onSubmit={async (next) => {
          if (next !== name) await command.mutateAsync({ type: 'renameTrip', tripId, name: next })
        }}
      />
    </>
  )
  return { entries, dialogs }
}

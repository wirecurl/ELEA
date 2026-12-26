import { EntryButton } from '@/components/selection/entry-buttons'
import type { Pin } from '@/lib/api/schema.gen'

import { usePinEntries } from './use-pin-entries'

/** Pins what the page shows, or takes the pin away. */
export function PinButton({ pin }: { pin: Pin }) {
  const pinEntries = usePinEntries()
  return pinEntries(pin).map((entry) => <EntryButton key={entry.key} entry={entry} />)
}

import { useEffect } from 'react'

import { stopCopies } from './follow-copies'
import { MissingCopies } from './missing-copies'

/** Says which copies are missing, and gives up those being made once the user is no longer signed in. */
export function CopiesSync() {
  useEffect(() => stopCopies, [])
  return <MissingCopies />
}

import { useEffect } from 'react'

import { stopCopies } from './follow-copies'

/** Gives up the copies being made once the user is no longer signed in. */
export function CopiesSync() {
  useEffect(() => stopCopies, [])
  return null
}

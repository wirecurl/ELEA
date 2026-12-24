import type { ReactNode } from 'react'
import { createPortal } from 'react-dom'

import { useHeaderSlots } from '@/components/header-slots'

/** The page's own actions, in the header before those of the app. */
export function HeaderActions({ children }: { children: ReactNode }) {
  const { actions } = useHeaderSlots()
  return actions && createPortal(children, actions)
}

import type { ReactNode } from 'react'

import { ComparisonContext } from './comparison-context'
import { useComparisonDialog } from './use-comparison-dialog'

export function ComparisonProvider({ children }: { children: ReactNode }) {
  const { show, dialog } = useComparisonDialog()
  return (
    <ComparisonContext value={show}>
      {children}
      {dialog}
    </ComparisonContext>
  )
}

import type { ReactNode } from 'react'

import { m } from '@/paraglide/messages'

/** The toolbar over the foot of a grid. */
export function BarFrame({ children }: { children: ReactNode }) {
  return (
    <div
      data-selection-bar
      className="pointer-events-none fixed inset-x-0 bottom-0 z-40 flex justify-center px-3 pb-[max(--spacing(3),env(safe-area-inset-bottom))] md:pb-6"
    >
      <div
        role="toolbar"
        aria-label={m.selection_label()}
        className="pointer-events-auto flex max-w-full items-center gap-0.5 rounded-full border bg-popover/95 p-1.5 text-popover-foreground shadow-lg backdrop-blur-xl motion-safe:animate-in motion-safe:fade-in-0 motion-safe:slide-in-from-bottom-4"
      >
        {children}
      </div>
    </div>
  )
}

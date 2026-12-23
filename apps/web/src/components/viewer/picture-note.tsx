import type { ReactNode } from 'react'

import { Spinner } from '@/components/ui/spinner'

/** Says over a photo which picture of it shows. It stays mounted without `children`, so that screen readers hear it. */
export function PictureNote({ loading = false, children }: { loading?: boolean; children?: ReactNode }) {
  return (
    <div role="status" className="flex max-w-full justify-center">
      {children && (
        <p className="flex items-center gap-2 rounded-2xl bg-scrim px-3.5 py-1.5 text-center text-sm font-semibold text-pretty text-scrim-foreground shadow-lg backdrop-blur-sm motion-safe:animate-in motion-safe:fade-in-0">
          {loading && <Spinner aria-hidden className="size-3.5 shrink-0" />}
          {children}
        </p>
      )}
    </div>
  )
}

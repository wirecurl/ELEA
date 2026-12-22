import type { ReactNode } from 'react'

import { PreferencesMenu } from '@/components/preferences'
import { useDocumentTitle } from '@/hooks/use-document-title'
import { PRODUCT_NAME } from '@/lib/product'

/** The frame of the pages shown before sign-in: name, a large title and the content in a narrow column. */
export function AuthLayout({
  title,
  description,
  children,
}: {
  title: string
  description?: ReactNode
  children?: ReactNode
}) {
  useDocumentTitle(title)
  return (
    <div className="relative flex min-h-svh flex-col items-center justify-center px-4 py-20 sm:px-6">
      <div className="absolute top-3 right-3 sm:top-5 sm:right-5">
        <PreferencesMenu />
      </div>
      <main className="flex w-full max-w-md flex-col gap-8">
        <header className="flex flex-col items-center gap-3 text-center">
          <p className="text-sm font-semibold tracking-wide text-primary">{PRODUCT_NAME}</p>
          <h1 className="text-title text-balance sm:text-display">{title}</h1>
          {description !== undefined && <p className="text-balance text-muted-foreground">{description}</p>}
        </header>
        {children}
      </main>
    </div>
  )
}

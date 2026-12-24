import { type ReactNode, useId } from 'react'

/** A titled part of a page, with an optional action beside the title. */
export function Section({
  title,
  description,
  action,
  children,
}: {
  title: string
  description?: string
  action?: ReactNode
  children: ReactNode
}) {
  const id = useId()
  return (
    <section aria-labelledby={id} className="flex flex-col gap-4">
      <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-3">
        {/* Asks for little width, so an icon stays at its side on phones as well. */}
        <div className="flex min-w-0 flex-1 basis-48 flex-col gap-1">
          <h2 id={id} className="text-headline max-[16rem]:hyphens-auto">
            {title}
          </h2>
          {description !== undefined && <p className="text-sm text-pretty text-muted-foreground">{description}</p>}
        </div>
        {action}
      </div>
      {children}
    </section>
  )
}

/** The column that holds a page's sections. */
export function SectionPage({ children }: { children: ReactNode }) {
  return <div className="flex w-full max-w-3xl flex-col gap-12 pt-2">{children}</div>
}

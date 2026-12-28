import { type ReactNode, useCallback, useEffect, useMemo, useState } from 'react'

import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { ShortcutsContext, type ShortcutSection, type ShortcutsOf } from '@/hooks/use-shortcuts'
import { asksForShortcuts, isTaken, ownsKeys, shortcutLabel } from '@/lib/shortcuts'
import { m } from '@/paraglide/messages'

/** All shortcuts of the place one is in. */
export function ShortcutsDialog({
  open,
  onOpenChange,
  sections,
  note,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  sections: readonly ShortcutSection[]
  /** What the mouse does there. */
  note?: string
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>{m.shortcuts_title()}</DialogTitle>
        </DialogHeader>
        <div className="gap-8 sm:columns-2">
          {sections.map(({ title, items }) => (
            <section key={title} className="mb-6 break-inside-avoid">
              <h3 className="mb-2 text-xs font-medium text-muted-foreground">{title}</h3>
              <dl className="flex flex-col gap-2 text-sm">
                {items.map(({ keys, label }) => (
                  <div
                    key={label}
                    className="flex items-baseline justify-between gap-x-4 gap-y-1 max-[21rem]:flex-wrap"
                  >
                    <dt>{label}</dt>
                    <dd className="flex max-w-full shrink-0 flex-wrap gap-1">
                      {keys
                        .flatMap((key) => key.split(' '))
                        .map((key) => (
                          <kbd
                            key={key}
                            className="rounded-md bg-muted px-1.5 py-0.5 font-sans text-xs whitespace-nowrap"
                          >
                            {shortcutLabel(key)}
                          </kbd>
                        ))}
                    </dd>
                  </div>
                ))}
              </dl>
            </section>
          ))}
        </div>
        {note !== undefined && <p className="text-xs text-muted-foreground">{note}</p>}
      </DialogContent>
    </Dialog>
  )
}

/** The shortcuts of the pages, behind the question mark: those that work everywhere and those of what a page shows. */
export function ShortcutsProvider({ children }: { children: ReactNode }) {
  const [open, setOpen] = useState(false)
  const [places, setPlaces] = useState<readonly ShortcutsOf[]>([])
  const add = useCallback((place: ShortcutsOf) => {
    setPlaces((current) => [...current, place])
    return () => setPlaces((current) => current.filter((other) => other !== place))
  }, [])
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (isTaken(event) || !asksForShortcuts(event) || ownsKeys(event.target)) return
      event.preventDefault()
      setOpen(true)
    }
    document.addEventListener('keydown', onKey)
    return () => document.removeEventListener('keydown', onKey)
  }, [])
  const value = useMemo(() => ({ add, show: () => setOpen(true) }), [add])
  return (
    <ShortcutsContext value={value}>
      {children}
      <ShortcutsDialog
        open={open}
        onOpenChange={setOpen}
        sections={[...places.flatMap((place) => place()), everywhere()]}
      />
    </ShortcutsContext>
  )
}

const everywhere = (): ShortcutSection => ({
  title: m.shortcuts_everywhere(),
  items: [
    { keys: ['/', 'Control+K'], label: m.shortcuts_search() },
    { keys: ['Control+B'], label: m.shortcuts_sidebar() },
    { keys: ['Shift+F10'], label: m.shortcuts_menu() },
    { keys: ['?'], label: m.shortcuts_title() },
  ],
})

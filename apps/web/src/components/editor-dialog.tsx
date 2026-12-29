import { Dialog as DialogPrimitive } from '@base-ui/react/dialog'
import { type ReactNode, type RefObject, useRef, useState } from 'react'

import { ConfirmDialog } from '@/components/confirm-dialog'
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '@/components/ui/sheet'
import { m } from '@/paraglide/messages'

/** What an editor needs of the dialog it is in. */
export interface InEditorDialog {
  /** For the editor itself, on which its shortcuts work at once. */
  ref: RefObject<HTMLDivElement | null>
  /** Hears whether closing would lose something. */
  onUnsaved: (unsaved: boolean) => void
  onCancel: () => void
  onSaved: () => void
}

/** An editor on the whole screen, which asks before it closes over what is not saved. */
export function EditorDialog({
  open,
  onOpenChange,
  children,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  children: (dialog: InEditorDialog) => ReactNode
}) {
  const editor = useRef<HTMLDivElement>(null)
  // Whether closing would lose something, and whether that is being asked about.
  const [unsaved, setUnsaved] = useState(false)
  const [asking, setAsking] = useState(false)
  const close = () => {
    setUnsaved(false)
    setAsking(false)
    onOpenChange(false)
  }
  const ask = () => (unsaved ? setAsking(true) : close())
  return (
    <DialogPrimitive.Root open={open} onOpenChange={(next) => (next ? onOpenChange(true) : ask())}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Popup
          // On the editor itself its shortcuts work at once; a focused button would show its tooltip first.
          initialFocus={editor}
          className="fixed inset-0 z-50 flex flex-col overflow-hidden bg-background text-foreground outline-none data-open:animate-in data-open:fade-in-0"
        >
          {children({ ref: editor, onUnsaved: setUnsaved, onCancel: ask, onSaved: close })}
          <ConfirmDialog
            open={asking}
            onOpenChange={setAsking}
            pending={false}
            onConfirm={close}
            confirmation={{
              title: m.edit_discard_title(),
              description: m.edit_discard_text(),
              confirm: m.edit_discard(),
              destructive: true,
            }}
          />
        </DialogPrimitive.Popup>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  )
}

export const EDITOR_BAR =
  'flex shrink-0 flex-wrap items-center gap-0.5 border-b px-2 max-[16rem]:gap-0 max-[16rem]:px-1 py-2 pt-[max(--spacing(2),env(safe-area-inset-top))] sm:gap-2 sm:px-3'

/** The name of the editor in its bar, for which phones have no room. */
export function EditorTitle({ children }: { children: string }) {
  return (
    <>
      <DialogPrimitive.Title className="min-w-0 flex-1 truncate text-center font-medium max-sm:sr-only">
        {children}
      </DialogPrimitive.Title>
      <span className="flex-1 sm:hidden" />
    </>
  )
}

/** The history beside what is edited, or over it where the screen is not `wide`. */
export function EditorHistory({
  wide,
  open,
  onOpenChange,
  children,
}: {
  wide: boolean
  open: boolean
  onOpenChange: (open: boolean) => void
  children: ReactNode
}) {
  return (
    <>
      {wide && open && (
        <aside aria-label={m.history_title()} className="w-72 shrink-0 overflow-y-auto border-r p-2 pt-4">
          {children}
        </aside>
      )}
      <Sheet open={!wide && open} onOpenChange={onOpenChange}>
        <SheetContent side="bottom" className="max-h-[70svh]">
          <SheetHeader className="pb-2">
            <SheetTitle>{m.history_title()}</SheetTitle>
            <SheetDescription>{m.history_description()}</SheetDescription>
          </SheetHeader>
          <div className="min-h-0 overflow-y-auto px-4 pb-[max(--spacing(4),env(safe-area-inset-bottom))]">
            {children}
          </div>
        </SheetContent>
      </Sheet>
    </>
  )
}

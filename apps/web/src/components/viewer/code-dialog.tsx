import { CopyIcon, ExternalLinkIcon } from 'lucide-react'
import { toast } from 'sonner'

import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { addressIn, visiblePieces } from '@/lib/code-text'
import { m } from '@/paraglide/messages'

/** What a QR code says. Whoever made the code chose it, so it is shown in full before anything is opened. */
export function CodeDialog({
  text,
  open,
  onOpenChange,
}: {
  text: string
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  const address = addressIn(text)
  const copy = () =>
    navigator.clipboard.writeText(address?.href ?? text).then(
      () => toast.success(m.ui_copied()),
      () => toast.error(m.viewer_code_copy_failed()),
    )
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{m.viewer_code()}</DialogTitle>
          <DialogDescription className="wrap-anywhere">
            {address ? m.viewer_code_address({ host: address.host }) : m.viewer_code_text()}
          </DialogDescription>
        </DialogHeader>
        <p
          data-code-text
          dir={address ? 'ltr' : 'auto'}
          className="max-h-64 overflow-y-auto rounded-2xl bg-muted p-3 text-sm wrap-anywhere whitespace-pre-wrap text-muted-foreground select-text"
        >
          {address ? (
            <>
              {address.before}
              <strong className="font-semibold text-foreground">{address.host}</strong>
              {address.after}
            </>
          ) : (
            visiblePieces(text).map((piece, index) =>
              piece.hidden ? (
                <span key={index} className="mx-0.5 rounded bg-foreground/10 px-1 text-xs">
                  {piece.text}
                </span>
              ) : (
                <span key={index} className="text-foreground">
                  {piece.text}
                </span>
              ),
            )
          )}
        </p>
        {address?.foreign && <p className="text-sm">{m.viewer_code_foreign()}</p>}
        <DialogFooter>
          <Button variant={address ? 'outline' : 'default'} onClick={() => void copy()}>
            <CopyIcon data-icon="inline-start" />
            {m.ui_copy()}
          </Button>
          {address && (
            <Button
              nativeButton={false}
              render={<a href={address.href} target="_blank" rel="noopener noreferrer" />}
              onClick={() => onOpenChange(false)}
            >
              <ExternalLinkIcon data-icon="inline-start" />
              {m.viewer_code_open()}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

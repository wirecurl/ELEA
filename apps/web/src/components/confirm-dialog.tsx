import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Spinner } from '@/components/ui/spinner'
import { m } from '@/paraglide/messages'

export interface Confirmation {
  title: string
  description: string
  confirm: string
  destructive?: boolean
}

/**
 * Asks before a change takes effect. It stays open while `pending`, so the answer arrives where it was asked;
 * `confirmation` is kept by the caller after closing, so the text does not vanish during the closing animation.
 */
export function ConfirmDialog({
  open,
  onOpenChange,
  confirmation,
  pending,
  waiting = false,
  onConfirm,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  confirmation: Confirmation | undefined
  pending: boolean
  /** Whether it is still being found out what is asked about; the question can only be dropped until then. */
  waiting?: boolean
  onConfirm: () => void
}) {
  return (
    <AlertDialog open={open} onOpenChange={(next) => pending || onOpenChange(next)}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{confirmation?.title}</AlertDialogTitle>
          <AlertDialogDescription>{confirmation?.description}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel disabled={pending}>{m.ui_cancel()}</AlertDialogCancel>
          <AlertDialogAction
            variant={confirmation?.destructive ? 'destructive' : 'default'}
            disabled={pending || waiting}
            onClick={onConfirm}
          >
            {(pending || waiting) && <Spinner data-icon="inline-start" />}
            {confirmation?.confirm}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  )
}

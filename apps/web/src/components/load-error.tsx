import { CircleAlertIcon } from 'lucide-react'

import { ActionAlert } from '@/components/action-alert'
import { AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { errorMessage } from '@/lib/api/errors'
import { m } from '@/paraglide/messages'

/** In place of content that could not be loaded, with a way to try again. */
export function LoadError({ error, onRetry }: { error: unknown; onRetry: () => void }) {
  return (
    <ActionAlert
      variant="destructive"
      action={
        <Button variant="outline" size="sm" onClick={onRetry}>
          {m.error_retry()}
        </Button>
      }
    >
      <CircleAlertIcon />
      <AlertDescription>{errorMessage(error)}</AlertDescription>
    </ActionAlert>
  )
}

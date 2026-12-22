import { toast } from 'sonner'

import { isApiError } from '@/lib/api/client'
import { errorMessage } from '@/lib/api/errors'

/** Shows a failed call as a toast. A session that ended needs none: the query client returns the app to sign-in. */
export function toastError(error: unknown) {
  if (!isApiError(error, 'unauthenticated')) toast.error(errorMessage(error))
}

import { useMutation, useQueryClient } from '@tanstack/react-query'

import { importsQuery } from '@/lib/api/endpoints'
import type { Import } from '@/lib/api/schema.gen'
import { toastError } from '@/lib/toast-error'

/** Has an import take a step and shows where that leaves it. */
export function useImportStep() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (step: () => Promise<Import>) => step(),
    onSuccess: (changed) => {
      queryClient.setQueryData(
        importsQuery.queryKey,
        (known) => known && { ...known, imports: known.imports.map((one) => (one.id === changed.id ? changed : one)) },
      )
    },
    onError: (error) => {
      toastError(error)
      void queryClient.invalidateQueries({ queryKey: importsQuery.queryKey })
    },
  })
}

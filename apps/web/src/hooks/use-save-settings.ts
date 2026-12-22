import { useMutation, useQueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'

import { settingsQuery, updateSettings } from '@/lib/api/endpoints'
import { m } from '@/paraglide/messages'

/** Saves a change to the server settings and says so. */
export function useSaveSettings(onError: (error: Error) => void) {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: updateSettings,
    onSuccess: (settings) => {
      queryClient.setQueryData(settingsQuery.queryKey, settings)
      toast.success(m.settings_saved())
    },
    onError,
  })
}

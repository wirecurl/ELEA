import { useMutation, useQueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'

import { isApiError } from '@/lib/api/client'
import { devicesQuery, noticesQuery, setDeviceUse } from '@/lib/api/endpoints'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** Says whether a device is still used, and so whether the user wants to hear that it stopped backing up. */
export function useDeviceUse() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ id, unused }: { id: string; name: string; unused: boolean }) => setDeviceUse(id, { unused }),
    onSuccess: (_, { name, unused }) =>
      toast.success(unused ? m.devices_unused_done({ name }) : m.devices_used_done({ name })),
    onError: (error) => {
      if (isApiError(error, 'device_not_found')) toast.info(m.error_device_not_found())
      else toastError(error)
    },
    onSettled: () =>
      Promise.all([devicesQuery, noticesQuery].map(({ queryKey }) => queryClient.invalidateQueries({ queryKey }))),
  })
}

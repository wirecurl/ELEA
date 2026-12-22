import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { LaptopIcon, SmartphoneIcon } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'

import { ConfirmDialog } from '@/components/confirm-dialog'
import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Skeleton } from '@/components/ui/skeleton'
import { isApiError } from '@/lib/api/client'
import { devicesQuery, revokeDevice } from '@/lib/api/endpoints'
import type { Device, DevicePlatform } from '@/lib/api/schema.gen'
import { formatDate, formatDateTime } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

const PLATFORMS: Record<DevicePlatform, { label: () => string; phone: boolean }> = {
  ios: { label: m.platform_ios, phone: true },
  android: { label: m.platform_android, phone: true },
  macos: { label: m.platform_macos, phone: false },
  windows: { label: m.platform_windows, phone: false },
  linux: { label: m.platform_linux, phone: false },
}

export function DevicesSection() {
  const queryClient = useQueryClient()
  const devices = useQuery(devicesQuery)
  const [target, setTarget] = useState<Device>()
  const [confirming, setConfirming] = useState(false)

  const revoke = useMutation({
    mutationFn: (device: Device) => revokeDevice(device.id),
    onSuccess: (_, device) => toast.success(m.devices_revoked({ name: device.name })),
    onError: (error) => {
      // Already revoked elsewhere: the list is out of date, which the refetch below shows.
      if (isApiError(error, 'device_not_found')) toast.info(m.error_device_not_found())
      else toastError(error)
    },
    onSettled: async () => {
      setConfirming(false)
      await queryClient.invalidateQueries({ queryKey: devicesQuery.queryKey })
    },
  })

  return (
    <Section title={m.devices_title()} description={m.devices_description()}>
      {devices.isPending ? (
        <Skeleton className="h-18" />
      ) : devices.isError ? (
        <LoadError error={devices.error} onRetry={() => void devices.refetch()} />
      ) : devices.data.length === 0 ? (
        <Empty className="border border-dashed">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <SmartphoneIcon />
            </EmptyMedia>
            <EmptyTitle>{m.devices_empty_title()}</EmptyTitle>
            <EmptyDescription>{m.devices_empty_description()}</EmptyDescription>
          </EmptyHeader>
        </Empty>
      ) : (
        <ItemGroup>
          {devices.data.map((device) => {
            const platform = PLATFORMS[device.platform]
            return (
              <Item key={device.id} role="listitem" variant="outline">
                <ItemMedia variant="icon">{platform.phone ? <SmartphoneIcon /> : <LaptopIcon />}</ItemMedia>
                <ItemContent className="min-w-0">
                  <ItemTitle>
                    <span className="truncate">{device.name}</span>
                    {device.current && <Badge variant="secondary">{m.devices_current()}</Badge>}
                  </ItemTitle>
                  <ItemDescription className="line-clamp-none">
                    {m.devices_last_seen({ platform: platform.label(), date: formatDateTime(device.lastSeenAt) })}
                    <br />
                    {m.devices_created({ date: formatDate(device.createdAt) })}
                  </ItemDescription>
                </ItemContent>
                <ItemActions>
                  <Button
                    variant="outline"
                    size="sm"
                    aria-label={m.devices_revoke_label({ name: device.name })}
                    onClick={() => {
                      setTarget(device)
                      setConfirming(true)
                    }}
                  >
                    {m.devices_revoke()}
                  </Button>
                </ItemActions>
              </Item>
            )
          })}
        </ItemGroup>
      )}
      <ConfirmDialog
        open={confirming}
        onOpenChange={setConfirming}
        pending={revoke.isPending}
        onConfirm={() => target && revoke.mutate(target)}
        confirmation={
          target && {
            title: m.devices_revoke_title({ name: target.name }),
            description: m.devices_revoke_description(),
            confirm: m.devices_revoke(),
            destructive: true,
          }
        }
      />
    </Section>
  )
}

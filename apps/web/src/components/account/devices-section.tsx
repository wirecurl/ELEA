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
import type { Device, DeviceBackup } from '@/lib/api/schema.gen'
import { formatCount, formatDate, formatDateTime } from '@/lib/format'
import { PLATFORMS } from '@/lib/platforms'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

import { useDeviceUse } from './use-device-use'

/** When a device last backed up, and what it said is left. */
function backupText({ activeAt, report }: DeviceBackup): string {
  const parts = [m.devices_backup({ date: formatDateTime(activeAt) })]
  if (report) {
    const { waiting, failed, leftOut } = report
    if (waiting > 0) parts.push(m.devices_backup_waiting({ count: waiting, shown: formatCount(waiting) }))
    if (failed > 0) parts.push(m.devices_backup_failed({ count: failed, shown: formatCount(failed) }))
    if (leftOut > 0) parts.push(m.devices_backup_left_out({ count: leftOut, shown: formatCount(leftOut) }))
    if (waiting + failed === 0) parts.push(m.devices_backup_done())
  }
  return parts.join(' · ')
}

export function DevicesSection() {
  const queryClient = useQueryClient()
  const devices = useQuery(devicesQuery)
  const [target, setTarget] = useState<Device>()
  const [confirming, setConfirming] = useState(false)
  const use = useDeviceUse()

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
                <ItemContent className="min-w-0 basis-52">
                  <ItemTitle>
                    <span className="truncate">{device.name}</span>
                    {device.current && <Badge variant="secondary">{m.devices_current()}</Badge>}
                    {device.backup?.silent && <Badge variant="destructive">{m.devices_silent()}</Badge>}
                    {device.backup?.unused && <Badge variant="outline">{m.devices_unused()}</Badge>}
                  </ItemTitle>
                  <ItemDescription className="line-clamp-none">
                    {m.devices_last_seen({ platform: platform.label(), date: formatDateTime(device.lastSeenAt) })}
                    <br />
                    {m.devices_created({ date: formatDate(device.createdAt) })}
                    {device.backup && (
                      <>
                        <br />
                        {backupText(device.backup)}
                      </>
                    )}
                  </ItemDescription>
                </ItemContent>
                <ItemActions className="ml-auto flex-wrap">
                  {device.backup && (
                    <Button
                      variant="ghost"
                      size="sm"
                      aria-label={
                        device.backup.unused
                          ? m.devices_used_label({ name: device.name })
                          : m.devices_unused_label({ name: device.name })
                      }
                      disabled={use.isPending}
                      onClick={() => use.mutate({ id: device.id, name: device.name, unused: !device.backup?.unused })}
                    >
                      {device.backup.unused ? m.devices_used() : m.devices_unused()}
                    </Button>
                  )}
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

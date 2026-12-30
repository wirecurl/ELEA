import { Link, type LinkProps } from '@tanstack/react-router'

import { useDeviceUse } from '@/components/account/use-device-use'
import { Button } from '@/components/ui/button'
import type { Alert, AlertSubject, SpaceLevel } from '@/lib/api/schema.gen'
import { formatCount, formatDate, formatDateTime } from '@/lib/format'
import { m } from '@/paraglide/messages'

import { Entry } from './entry'

const SPACE: Record<SpaceLevel, () => string> = {
  enough: m.storage_low_hint,
  low: m.storage_low_hint,
  derivedWaits: m.storage_derived_waits_hint,
  full: m.storage_full_hint,
}

interface Text {
  title: string
  description: string
  /** Where to look into it. */
  page: { to: LinkProps['to']; label: string }
}

function textOf(about: AlertSubject): Text {
  switch (about.type) {
    case 'space':
      if (about.away)
        return {
          title: m.storage_originals_away(),
          description: m.storage_originals_away_hint(),
          page: { to: '/admin/storage', label: m.nav_storage() },
        }
      return {
        title: about.originals
          ? m.alerts_space()
          : about.database
            ? m.alerts_space_database()
            : m.alerts_space_derived(),
        description: SPACE[about.level](),
        page: { to: '/admin/storage', label: m.nav_storage() },
      }
    case 'snapshotFailed':
      return {
        title: m.alerts_snapshot_failed(),
        description: m.alerts_snapshot_hint(),
        page: { to: '/admin/backups', label: m.nav_backups() },
      }
    case 'snapshotOverdue':
      return {
        title: m.alerts_snapshot_overdue(),
        description: m.alerts_snapshot_hint(),
        page: { to: '/admin/backups', label: m.nav_backups() },
      }
    case 'damage':
      return {
        title: m.alerts_damage({ count: about.originals, shown: formatCount(about.originals) }),
        description: m.alerts_damage_hint(),
        page: { to: '/admin/integrity', label: m.nav_integrity() },
      }
    case 'silentDevice':
      return {
        title: m.alerts_silent_device({ name: about.name, date: formatDate(about.lastSeenAt) }),
        description: m.alerts_silent_device_hint(),
        page: { to: '/account', label: m.devices_title() },
      }
  }
}

/** Something that needs attention, with the page to look into it. It goes by itself once it is solved. */
export function AlertEntry({ alert, onLeave }: { alert: Alert; onLeave: () => void }) {
  const { title, description, page } = textOf(alert.about)
  return (
    <Entry
      id={alert.id}
      seenAt={alert.seenAt}
      title={title}
      description={formatDateTime(alert.createdAt)}
      details={<p className="text-sm text-pretty text-muted-foreground">{description}</p>}
      actions={
        <>
          <Button size="sm" variant="secondary" nativeButton={false} render={<Link to={page.to} />} onClick={onLeave}>
            {page.label}
          </Button>
          {alert.about.type === 'silentDevice' && <Unused id={alert.about.deviceId} name={alert.about.name} />}
        </>
      }
    />
  )
}

function Unused({ id, name }: { id: string; name: string }) {
  const change = useDeviceUse()
  return (
    <Button
      size="sm"
      variant="ghost"
      disabled={change.isPending}
      onClick={() => change.mutate({ id, name, unused: true })}
    >
      {m.devices_unused()}
    </Button>
  )
}

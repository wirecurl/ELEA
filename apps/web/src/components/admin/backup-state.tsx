import { useQuery } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { CircleCheckIcon, ClockIcon, HardDriveIcon, type LucideIcon, TriangleAlertIcon } from 'lucide-react'
import { type ReactNode, useState } from 'react'

import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Item, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { integrityQuery, snapshotsQuery } from '@/lib/api/endpoints'
import type { Integrity, Snapshot } from '@/lib/api/schema.gen'
import { formatCount, formatDateTime } from '@/lib/format'
import { BACKUP_GUIDE } from '@/lib/product'
import { m } from '@/paraglide/messages'

/** The server warns after the same time. */
const OVERDUE_MS = 48 * 60 * 60 * 1000

/** Whether the photos and what belongs to them could be brought back, in three sentences. */
export function BackupState() {
  const snapshots = useQuery(snapshotsQuery)
  const integrity = useQuery(integrityQuery)
  return (
    <Card>
      <CardHeader>
        <CardTitle>{m.backup_state_title()}</CardTitle>
      </CardHeader>
      <CardContent>
        <ItemGroup>
          {snapshots.data && <LastSnapshot latest={snapshots.data[0]} />}
          {integrity.data && integrity.data.originals > 0 && <Originals integrity={integrity.data} />}
          <Line icon={HardDriveIcon} title={m.backup_elsewhere()}>
            {m.backup_elsewhere_hint()}{' '}
            <a href={BACKUP_GUIDE} target="_blank" rel="noreferrer">
              {m.backup_guide()}
            </a>
          </Line>
        </ItemGroup>
      </CardContent>
    </Card>
  )
}

function Line({
  icon: Icon,
  tone = 'text-muted-foreground',
  title,
  children,
}: {
  icon: LucideIcon
  tone?: string
  title: string
  children: ReactNode
}) {
  return (
    <Item role="listitem" size="sm" className="px-0">
      <ItemMedia variant="icon" className={tone}>
        <Icon />
      </ItemMedia>
      <ItemContent>
        <ItemTitle className="line-clamp-none">{title}</ItemTitle>
        <ItemDescription className="line-clamp-none">{children}</ItemDescription>
      </ItemContent>
    </Item>
  )
}

const GOOD = { icon: CircleCheckIcon, tone: 'text-primary' }
const BAD = { icon: TriangleAlertIcon, tone: 'text-destructive' }

function LastSnapshot({ latest }: { latest: Snapshot | undefined }) {
  const [openedAt] = useState(Date.now)
  if (latest === undefined) {
    return (
      <Line {...BAD} title={m.backup_no_snapshot()}>
        {m.backup_no_snapshot_hint()}
      </Line>
    )
  }
  const overdue = openedAt - Date.parse(latest.createdAt) > OVERDUE_MS
  return (
    <Line {...(overdue ? BAD : GOOD)} title={m.backup_last_snapshot({ date: formatDateTime(latest.createdAt) })}>
      {overdue ? m.backup_last_snapshot_old() : m.backup_last_snapshot_hint()}
    </Line>
  )
}

function Originals({ integrity: { problems, checked, originals } }: { integrity: Integrity }) {
  if (problems.length > 0) {
    return (
      <Line {...BAD} title={m.integrity_problems({ count: problems.length, shown: formatCount(problems.length) })}>
        <Link to="/admin/integrity">{m.backup_originals_details()}</Link>
      </Line>
    )
  }
  if (checked === 0) {
    return (
      <Line icon={ClockIcon} title={m.backup_originals_none()}>
        {m.backup_originals_hint()}
      </Line>
    )
  }
  const title =
    checked >= originals
      ? m.backup_originals_ok()
      : m.backup_originals_partly({ checked: formatCount(checked), originals: formatCount(originals) })
  return (
    <Line {...GOOD} title={title}>
      {m.backup_originals_hint()}
    </Line>
  )
}

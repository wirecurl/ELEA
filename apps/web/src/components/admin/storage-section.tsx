import { useQuery } from '@tanstack/react-query'
import {
  BrainCircuitIcon,
  CloudUploadIcon,
  DatabaseBackupIcon,
  DatabaseIcon,
  FilmIcon,
  ImageIcon,
  ImagesIcon,
  type LucideIcon,
  MapIcon,
  ScanFaceIcon,
  TriangleAlertIcon,
} from 'lucide-react'

import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Item, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Progress } from '@/components/ui/progress'
import { Skeleton } from '@/components/ui/skeleton'
import { storageQuery } from '@/lib/api/endpoints'
import type { SpaceLevel, StorageReport, StorageUsage, StorageVolume } from '@/lib/api/schema.gen'
import { formatBytes, formatDateTime } from '@/lib/format'
import { m } from '@/paraglide/messages'

const MEASURING_POLL_MS = 2_000

interface Part {
  key: Exclude<keyof StorageUsage, 'measuredAt'>
  /** The directory it lies in, and so the disk. */
  derived: boolean
  label: () => string
  description: () => string
  icon: LucideIcon
}

const PARTS: Part[] = [
  {
    key: 'originals',
    derived: false,
    label: m.storage_originals,
    description: m.storage_originals_hint,
    icon: ImagesIcon,
  },
  {
    key: 'database',
    derived: false,
    label: m.storage_database,
    description: m.storage_database_hint,
    icon: DatabaseIcon,
  },
  {
    key: 'snapshots',
    derived: false,
    label: m.storage_snapshots,
    description: m.storage_snapshots_hint,
    icon: DatabaseBackupIcon,
  },
  {
    key: 'uploads',
    derived: false,
    label: m.storage_uploads,
    description: m.storage_uploads_hint,
    icon: CloudUploadIcon,
  },
  {
    key: 'thumbnails',
    derived: true,
    label: m.storage_thumbnails,
    description: m.storage_thumbnails_hint,
    icon: ImageIcon,
  },
  {
    key: 'transcodes',
    derived: true,
    label: m.storage_transcodes,
    description: m.storage_transcodes_hint,
    icon: FilmIcon,
  },
  { key: 'faces', derived: true, label: m.storage_faces, description: m.storage_faces_hint, icon: ScanFaceIcon },
  { key: 'mapTiles', derived: true, label: m.storage_map_tiles, description: m.storage_map_tiles_hint, icon: MapIcon },
  {
    key: 'models',
    derived: true,
    label: m.storage_models,
    description: m.storage_models_hint,
    icon: BrainCircuitIcon,
  },
]

const WARNINGS: Record<Exclude<SpaceLevel, 'enough'>, { title: () => string; description: () => string }> = {
  low: { title: m.storage_low, description: m.storage_low_hint },
  derivedWaits: { title: m.storage_derived_waits, description: m.storage_derived_waits_hint },
  full: { title: m.storage_full, description: m.storage_full_hint },
}

/** How full the server's disks are and what its files take up on them. */
export function StorageSection() {
  const storage = useQuery({
    ...storageQuery,
    refetchInterval: (query) => (query.state.data?.usage === null ? MEASURING_POLL_MS : false),
  })
  return (
    <Section title={m.storage_title()} description={m.storage_description()}>
      {storage.isPending ? (
        <Skeleton className="h-32" />
      ) : storage.isError ? (
        <LoadError error={storage.error} onRetry={() => void storage.refetch()} />
      ) : (
        <Report report={storage.data} />
      )}
    </Section>
  )
}

function Report({ report: { volumes, usage } }: { report: StorageReport }) {
  return (
    <>
      {volumes.length === 0 && <p className="text-sm text-muted-foreground">{m.storage_unknown()}</p>}
      {volumes.map((volume) => (
        <Volume key={String(volume.data)} volume={volume} usage={usage ?? undefined} />
      ))}
      <Card>
        <CardHeader>
          <CardTitle>{m.storage_usage_title()}</CardTitle>
          <CardDescription>
            {usage ? m.storage_measured({ date: formatDateTime(usage.measuredAt) }) : m.storage_measuring()}
          </CardDescription>
        </CardHeader>
        <CardContent>
          {usage ? (
            <ItemGroup aria-label={m.storage_usage_title()} className="gap-4">
              {PARTS.map((part) => (
                <PartItem key={part.key} part={part} size={usage[part.key]} />
              ))}
            </ItemGroup>
          ) : (
            <Skeleton className="h-64" />
          )}
        </CardContent>
      </Card>
    </>
  )
}

function volumeTitle({ data, derived }: StorageVolume): string {
  if (data && derived) return m.storage_volume_all()
  return data ? m.storage_volume_data() : m.storage_volume_derived()
}

function Volume({ volume, usage }: { volume: StorageVolume; usage?: StorageUsage }) {
  const used = volume.total - volume.free
  const own =
    usage &&
    PARTS.filter(({ derived }) => (derived ? volume.derived : volume.data)).reduce(
      (sum, { key }) => sum + usage[key],
      0,
    )
  const title = volumeTitle(volume)
  const warning = volume.level === 'enough' ? undefined : WARNINGS[volume.level]
  return (
    <>
      {warning && (
        <Alert variant={volume.level === 'low' ? 'default' : 'destructive'}>
          <TriangleAlertIcon />
          <AlertTitle>{warning.title()}</AlertTitle>
          <AlertDescription>{warning.description()}</AlertDescription>
        </Alert>
      )}
      <Card>
        <CardHeader>
          <CardTitle>{title}</CardTitle>
          <CardDescription>
            {m.storage_free({ free: formatBytes(volume.free), total: formatBytes(volume.total) })}
          </CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-3">
          <Progress value={volume.total > 0 ? (used / volume.total) * 100 : 0} aria-label={title} />
          {own !== undefined && (
            <p className="text-sm text-muted-foreground tabular-nums">
              {m.storage_shares({
                own: formatBytes(own),
                // The files changed since they were measured, and a file system may store them smaller.
                others: formatBytes(Math.max(0, used - own)),
              })}
            </p>
          )}
        </CardContent>
      </Card>
    </>
  )
}

function PartItem({ part: { label, description, icon: Icon }, size }: { part: Part; size: number }) {
  return (
    <Item role="listitem" size="sm" className="flex-nowrap p-0">
      <ItemMedia variant="icon">
        <Icon />
      </ItemMedia>
      <ItemContent className="min-w-0">
        <ItemTitle>{label()}</ItemTitle>
        <ItemDescription className="line-clamp-none">{description()}</ItemDescription>
      </ItemContent>
      <span className="shrink-0 text-sm tabular-nums">{formatBytes(size)}</span>
    </Item>
  )
}

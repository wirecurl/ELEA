import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  ArchiveIcon,
  BrushCleaningIcon,
  CalendarClockIcon,
  CopyIcon,
  FilesIcon,
  FolderSyncIcon,
  ImageIcon,
  ImportIcon,
  type LucideIcon,
  MapPinIcon,
  PauseIcon,
  PlayIcon,
  ScanFaceIcon,
  ScanSearchIcon,
  ScanTextIcon,
  ShieldCheckIcon,
  StepForwardIcon,
  SquareUserIcon,
  TagsIcon,
  UserPlusIcon,
  VideoIcon,
} from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'

import { folderName } from '@/components/import/folder-name'
import { IconButton } from '@/components/icon-button'
import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { jobQueuesQuery, retryJobQueue, runJobQueue, updateJobQueue } from '@/lib/api/endpoints'
import type { JobAction, JobObstacle, JobQueue, JobQueueName, JobSchedule } from '@/lib/api/schema.gen'
import { formatCount, formatDateTime, formatTime } from '@/lib/format'
import { timeHere } from '@/lib/server-time'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

import { ScheduleDialog } from './schedule-dialog'

/** How often the queues are read again; nothing tells that a job began or ended. */
export const POLL_MS = 3000

const QUEUES: Record<JobQueueName, { label: () => string; description: () => string; icon: LucideIcon }> = {
  pictures: { label: m.jobs_pictures, description: m.jobs_pictures_description, icon: ImageIcon },
  videos: { label: m.jobs_videos, description: m.jobs_videos_description, icon: VideoIcon },
  imports: { label: m.jobs_imports, description: m.jobs_imports_description, icon: ImportIcon },
  folder: { label: m.jobs_folder, description: m.jobs_folder_description, icon: FolderSyncIcon },
  search: { label: m.nav_smart_search, description: m.jobs_search_description, icon: ScanSearchIcon },
  faces: { label: m.nav_faces, description: m.jobs_faces_description, icon: ScanFaceIcon },
  text: { label: m.nav_text_recognition, description: m.jobs_text_description, icon: ScanTextIcon },
  subjects: { label: m.nav_subjects, description: m.jobs_subjects_description, icon: SquareUserIcon },
  duplicates: { label: m.nav_duplicates, description: m.jobs_duplicates_description, icon: CopyIcon },
  places: { label: m.jobs_places, description: m.jobs_places_description, icon: MapPinIcon },
  metadata: { label: m.jobs_metadata, description: m.jobs_metadata_description, icon: TagsIcon },
  copies: { label: m.jobs_copies, description: m.jobs_copies_description, icon: FilesIcon },
  guests: { label: m.nav_admin_guests, description: m.jobs_guests_description, icon: UserPlusIcon },
  snapshots: { label: m.nav_backups, description: m.jobs_snapshots_description, icon: ArchiveIcon },
  integrity: { label: m.nav_integrity, description: m.jobs_integrity_description, icon: ShieldCheckIcon },
  maintenance: { label: m.jobs_maintenance, description: m.jobs_maintenance_description, icon: BrushCleaningIcon },
}

const OBSTACLES: Record<JobObstacle, () => string> = {
  space: m.jobs_obstacle_space,
  originals: m.jobs_obstacle_originals,
}

type Change = (name: JobQueueName) => Promise<JobQueue[]>
type Named = (values: { name: string }) => string

const ACTIONS: Record<JobAction, { send: Change; done: Named; doneVideos?: Named }> = {
  run: { send: runJobQueue, done: m.jobs_run_done },
  pause: {
    send: (name) => updateJobQueue(name, { paused: true }),
    done: m.jobs_pause_done,
    doneVideos: m.jobs_pause_done_videos,
  },
  resume: { send: (name) => updateJobQueue(name, { paused: false }), done: m.jobs_resume_done },
  retry: { send: retryJobQueue, done: m.jobs_retry_done },
}

/** The actions beside the name of a queue; trying again stands with what failed. */
const ICONS: Record<Exclude<JobAction, 'retry'>, { label: Named; icon: LucideIcon }> = {
  run: { label: m.jobs_run, icon: PlayIcon },
  pause: { label: m.jobs_pause, icon: PauseIcon },
  resume: { label: m.jobs_resume, icon: StepForwardIcon },
}

/** What the server does in the background, by what it is for, and what of it an admin can start, pause and repeat. */
export function JobsSection() {
  const queues = useQuery({ ...jobQueuesQuery, refetchInterval: POLL_MS })
  return (
    <Section title={m.nav_jobs()} description={m.jobs_description()}>
      {queues.isPending ? (
        <Skeleton className="h-96" />
      ) : queues.isError ? (
        <LoadError error={queues.error} onRetry={() => void queues.refetch()} />
      ) : (
        <ItemGroup aria-label={m.nav_jobs()} className="gap-2.5">
          {queues.data.map((queue) => (
            <QueueItem key={queue.name} queue={queue} />
          ))}
        </ItemGroup>
      )}
    </Section>
  )
}

function QueueItem({ queue }: { queue: JobQueue }) {
  const queryClient = useQueryClient()
  const [scheduling, setScheduling] = useState(false)
  const { label, description, icon: Icon } = QUEUES[queue.name]
  const name = label()
  const change = useMutation({
    mutationFn: async (action: JobAction) => {
      // An answer from before the change must not replace the one that follows it.
      await queryClient.cancelQueries({ queryKey: jobQueuesQuery.queryKey })
      return ACTIONS[action].send(queue.name)
    },
    onSuccess: (queues, action) => {
      queryClient.setQueryData(jobQueuesQuery.queryKey, queues)
      const { done, doneVideos = done } = ACTIONS[action]
      toast.success((queue.name === 'videos' ? doneVideos : done)({ name }))
    },
    onError: async (error) => {
      toastError(error)
      await queryClient.invalidateQueries({ queryKey: jobQueuesQuery.queryKey })
    },
  })
  const { lastFailure, obstacle, schedule } = queue
  return (
    <Item role="listitem" variant="outline" size="sm" aria-label={name}>
      <ItemMedia variant="icon">
        <Icon />
      </ItemMedia>
      <ItemContent className="min-w-0 flex-[1_1_14rem]">
        <ItemTitle className="flex-wrap">
          <span>{name}</span>
          <State queue={queue} />
        </ItemTitle>
        <ItemDescription className="line-clamp-none">{description()}</ItemDescription>
        {schedule && <Schedule queue={queue.name} schedule={schedule} />}
        <Counts queue={queue} />
        {obstacle && <p className="text-sm">{OBSTACLES[obstacle]()}</p>}
        {lastFailure && (
          <div className="mt-1 flex flex-col items-start gap-1.5 text-sm">
            <span className="text-destructive">
              {m.jobs_failed({
                count: queue.failed,
                shown: formatCount(queue.failed),
                date: formatDateTime(lastFailure.failedAt),
              })}
            </span>
            {lastFailure.message && (
              <code className="max-h-32 max-w-full overflow-y-auto rounded-lg bg-muted px-2 py-1 font-mono text-xs whitespace-pre-wrap wrap-anywhere">
                {lastFailure.message}
              </code>
            )}
            {queue.actions.includes('retry') && (
              <Button variant="outline" size="sm" disabled={change.isPending} onClick={() => change.mutate('retry')}>
                {m.jobs_retry()}
              </Button>
            )}
          </div>
        )}
      </ItemContent>
      <ItemActions className="ml-auto self-start">
        {queue.actions.map((action) => {
          if (action === 'retry') return null
          const { label: actionLabel, icon: ActionIcon } = ICONS[action]
          return (
            <IconButton
              key={action}
              label={actionLabel({ name })}
              disabled={change.isPending}
              onClick={() => change.mutate(action)}
            >
              <ActionIcon />
            </IconButton>
          )
        })}
        {schedule && (
          <IconButton label={m.schedule_of({ name })} onClick={() => setScheduling(true)}>
            <CalendarClockIcon />
          </IconButton>
        )}
      </ItemActions>
      {schedule && (
        <ScheduleDialog
          queue={queue.name}
          name={name}
          schedule={schedule}
          open={scheduling}
          onOpenChange={setScheduling}
        />
      )}
    </Item>
  )
}

function State({ queue }: { queue: JobQueue }) {
  return (
    <>
      {!queue.enabled && <Badge variant="outline">{m.jobs_off()}</Badge>}
      {queue.paused && <Badge variant="secondary">{m.jobs_paused()}</Badge>}
      {queue.running > 0 && (
        <Badge>
          <Spinner data-icon="inline-start" />
          {m.jobs_running()}
        </Badge>
      )}
    </>
  )
}

function Schedule({ queue, schedule }: { queue: JobQueueName; schedule: JobSchedule }) {
  const { at, folder, nextAt } = schedule
  const daily = timeHere(at, schedule) === undefined ? m.schedule_daily : m.schedule_daily_elsewhere
  return (
    <p className="text-sm text-muted-foreground tabular-nums wrap-anywhere">
      {nextAt == null ? m.schedule_none() : daily({ time: formatTime(at), next: formatDateTime(nextAt) })}
      {queue === 'imports' && ` ${m.schedule_immich_only()}`}
      {folder && ` ${m.schedule_folder_of({ folder: folderName(folder.folder), name: folder.userName })}`}
    </p>
  )
}

function Counts({ queue }: { queue: JobQueue }) {
  if (queue.running === 0 && queue.waiting === 0) return null
  return (
    <p className="text-sm text-muted-foreground tabular-nums">
      {m.jobs_counts({ running: formatCount(queue.running), waiting: formatCount(queue.waiting) })}
    </p>
  )
}

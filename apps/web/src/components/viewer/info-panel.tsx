import { useQuery } from '@tanstack/react-query'
import {
  CalendarIcon,
  CameraIcon,
  ChevronDownIcon,
  DownloadIcon,
  FileIcon,
  HistoryIcon,
  ImageIcon,
  type LucideIcon,
  MapPinIcon,
  PencilIcon,
  ScissorsIcon,
  SlidersHorizontalIcon,
  SquareLibraryIcon,
  StarIcon,
  Undo2Icon,
  UserPlusIcon,
  UsersIcon,
  XIcon,
} from 'lucide-react'

import { IconButton, IconLink } from '@/components/icon-button'
import { LeadingText } from '@/components/leading-text'
import { usePhotoEdits } from '@/components/photo-edit/use-photo-edits'
import { ASSET_KEYS } from '@/components/selection/asset-keys'
import { Button } from '@/components/ui/button'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { Skeleton } from '@/components/ui/skeleton'
import { useVideoTrims } from '@/components/video-trim/use-video-trims'
import { librariesQuery, originalUrl } from '@/lib/api/endpoints'
import type { Asset, AssetTrim, CaptureSource, EditState as EditStateName } from '@/lib/api/schema.gen'
import { useDrawnEdit } from '@/lib/drawn-edits'
import { cameraName, formatName } from '@/lib/duplicates/facts'
import {
  formatBytes,
  formatCoordinates,
  formatCount,
  formatDateTime,
  formatMoment,
  formatOffset,
  formatPlace,
  formatTenths,
  formatWallClock,
} from '@/lib/format'
import { m } from '@/paraglide/messages'

import { Caption } from './caption'
import { Faces } from './faces'
import { Labels, LabelsEditor } from './labels'
import { resourceName, roleName, shownResource } from './resource'
import { FACE_KEYS } from './use-face-tools'

const SOURCES: Record<CaptureSource, () => string> = {
  offset: m.capture_source_offset,
  gps: m.capture_source_gps,
  local: m.capture_source_local,
  client: m.capture_source_client,
}

/**
 * What people look for in a photo first: who is on it, when and where it was taken. Then what is behind it: the
 * camera, its size, its edit, its library and its files to download.
 */
export function InfoPanel({
  asset,
  onEdit,
  onHistory,
  onCorrectTime,
  onCorrectLocation,
  onPlaceFace,
  onMarkFace,
  onClose,
}: {
  asset: Asset | undefined
  onEdit: () => void
  onHistory: () => void
  onCorrectTime: () => void
  onCorrectLocation: () => void
  /** Starts adding somebody to the photo, or moving the frame of a face; absent where that cannot be done. */
  onPlaceFace?: (faceId?: string) => void
  /** Told which face is pointed at, and nothing once none is. */
  onMarkFace: (faceId: string | undefined) => void
  onClose: () => void
}) {
  return (
    <aside
      aria-label={m.viewer_info()}
      // A sheet at the foot on phones; from md up a card of glass, as the controls are.
      className="relative flex min-h-0 flex-col overflow-y-auto overscroll-contain rounded-t-3xl border-t border-glass-border bg-popover/85 text-popover-foreground shadow-2xl backdrop-blur-2xl backdrop-saturate-150 md:pointer-events-auto md:rounded-2xl md:border md:bg-glass md:text-foreground md:shadow-lg md:backdrop-blur-xl"
    >
      <div className="flex items-center justify-between gap-2 px-5 pt-4 pb-2">
        <h2 className="text-headline">{m.viewer_info()}</h2>
        <IconButton label={m.ui_close()} onClick={onClose}>
          <XIcon />
        </IconButton>
      </div>
      {asset ? (
        <Details
          asset={asset}
          onEdit={onEdit}
          onHistory={onHistory}
          onCorrectTime={onCorrectTime}
          onCorrectLocation={onCorrectLocation}
          onPlaceFace={onPlaceFace}
          onMarkFace={onMarkFace}
        />
      ) : (
        <div className="flex flex-col gap-3 px-5 py-3">
          <Skeleton className="h-10" />
          <Skeleton className="h-10" />
          <Skeleton className="h-24" />
        </div>
      )}
    </aside>
  )
}

function Details({
  asset,
  onEdit,
  onHistory,
  onCorrectTime,
  onCorrectLocation,
  onPlaceFace,
  onMarkFace,
}: {
  asset: Asset
  onEdit: () => void
  onHistory: () => void
  onCorrectTime: () => void
  onCorrectLocation: () => void
  onPlaceFace?: (faceId?: string) => void
  onMarkFace: (faceId: string | undefined) => void
}) {
  const libraries = useQuery(librariesQuery)
  const library = libraries.data?.find((entry) => entry.id === asset.libraryId)
  const libraryName =
    library?.kind === 'personal' ? m.library_personal() : (library?.name ?? (library && m.library_shared()))
  const camera = cameraName(asset.camera)
  const shown = shownFacts(asset)

  return (
    <div className="flex flex-col gap-5 px-5 pt-2 pb-6 text-sm">
      <Caption asset={asset} />
      <dl className="flex flex-col gap-4">
        {(asset.faces.length > 0 || onPlaceFace) && (
          <Entry
            icon={UsersIcon}
            term={m.info_people()}
            action={
              onPlaceFace && (
                <EditButton
                  label={m.face_add()}
                  shortcut={FACE_KEYS.add}
                  icon={UserPlusIcon}
                  onClick={() => onPlaceFace()}
                />
              )
            }
          >
            <Faces key={asset.id} asset={asset} onMove={(faceId) => onPlaceFace?.(faceId)} onMark={onMarkFace} />
          </Entry>
        )}
        <Entry
          icon={CalendarIcon}
          term={m.info_taken()}
          action={
            <EditButton label={m.action_correct_time()} shortcut={ASSET_KEYS.captureTime} onClick={onCorrectTime} />
          }
        >
          {asset.capture ? (
            <>
              <Main>{formatWallClock(asset.capture.local)}</Main>
              <Detail>
                {joined(
                  typeof asset.capture.offsetSeconds === 'number' && formatOffset(asset.capture.offsetSeconds),
                  // A corrected time comes from a person.
                  !asset.captureCorrection && SOURCES[asset.capture.source](),
                )}
              </Detail>
            </>
          ) : (
            <>
              <Main>{m.info_no_capture_time()}</Main>
              <Detail>{m.info_added({ date: formatDateTime(asset.createdAt) })}</Detail>
            </>
          )}
          {asset.captureCorrection && (
            <Detail>
              {asset.captureCorrection.original
                ? m.info_corrected({
                    value: formatMoment(
                      asset.captureCorrection.original.local,
                      asset.captureCorrection.original.offsetSeconds,
                    ),
                  })
                : m.info_corrected_time_none()}
            </Detail>
          )}
        </Entry>
        <Entry
          icon={MapPinIcon}
          term={m.info_location()}
          action={
            <EditButton
              label={m.action_correct_location()}
              shortcut={ASSET_KEYS.location}
              onClick={onCorrectLocation}
            />
          }
        >
          {asset.place && <Main>{formatPlace(asset.place)}</Main>}
          {asset.location ? (
            <Detail>
              <span className="tabular-nums">
                {formatCoordinates(asset.location.latitude, asset.location.longitude)}
              </span>
            </Detail>
          ) : (
            <Detail>{m.correct_location_none()}</Detail>
          )}
          {asset.locationCorrection && (
            <Detail>
              {asset.locationCorrection.original
                ? m.info_corrected({
                    value: formatCoordinates(
                      asset.locationCorrection.original.latitude,
                      asset.locationCorrection.original.longitude,
                    ),
                  })
                : m.info_corrected_location_none()}
            </Detail>
          )}
        </Entry>
      </dl>
      <dl className="flex flex-col gap-3 border-t border-glass-border pt-4">
        <Entry icon={StarIcon} term={m.info_labels()} action={<LabelsEditor key={asset.id} asset={asset} />}>
          <Labels asset={asset} />
        </Entry>
        {(camera || asset.camera?.lens) && (
          <Entry icon={CameraIcon} term={m.info_camera()}>
            {camera && <span>{camera}</span>}
            {asset.camera?.lens && <Detail>{asset.camera.lens}</Detail>}
          </Entry>
        )}
        {shown !== '' && (
          <Entry icon={ImageIcon} term={m.info_dimensions()}>
            <span className="tabular-nums">{shown}</span>
          </Entry>
        )}
        {asset.edit && (
          <Entry
            icon={SlidersHorizontalIcon}
            term={m.info_edit()}
            action={<EditButton label={m.action_edit()} shortcut={ASSET_KEYS.edit} onClick={onEdit} />}
          >
            <EditState asset={asset} state={asset.edit.state} onHistory={onHistory} />
          </Entry>
        )}
        {asset.trim && (
          <Entry
            icon={ScissorsIcon}
            term={m.info_trim()}
            action={<EditButton label={m.action_trim()} shortcut={ASSET_KEYS.edit} onClick={onEdit} />}
          >
            <TrimState asset={asset} trim={asset.trim} onHistory={onHistory} />
          </Entry>
        )}
        {libraryName && (
          <Entry icon={SquareLibraryIcon} term={m.info_library()}>
            <span>{libraryName}</span>
            {library?.kind === 'shared' && <Detail>{m.info_contributor({ name: asset.contributor.name })}</Detail>}
            {asset.guestName != null && <Detail>{m.info_guest({ name: asset.guestName })}</Detail>}
          </Entry>
        )}
        <Entry icon={FileIcon} term={m.info_files()}>
          <Files asset={asset} />
        </Entry>
      </dl>
    </div>
  )
}

/** More files than this wait behind their number. */
const FILES_SHOWN = 2

/** The files to download. What the panel says of the only one already, its size and how large its picture is, is left out. */
function Files({ asset }: { asset: Asset }) {
  const { resources } = asset
  const several = resources.length > 1
  const list = (
    <ul className="flex flex-col gap-1">
      {resources.map((resource) => (
        <li key={resource.id} className="flex items-center gap-2">
          <div className="flex min-w-0 flex-1 flex-col">
            <span className="truncate">{resourceName(resource)}</span>
            {(several || asset.edit?.rendering) && (
              <Detail>
                {joined(
                  resource.originalFilename != null && roleName(resource.role),
                  formatBytes(resource.size),
                  resource.width &&
                    resource.height &&
                    (resource.width !== asset.width || resource.height !== asset.height) &&
                    m.info_pixels({ width: resource.width, height: resource.height }),
                )}
              </Detail>
            )}
          </div>
          <IconLink
            label={m.info_download_file({ name: resourceName(resource) })}
            render={<a href={originalUrl(asset.id, resource.id)} download />}
          >
            <DownloadIcon />
          </IconLink>
        </li>
      ))}
    </ul>
  )
  if (resources.length <= FILES_SHOWN) return list
  return (
    <Collapsible>
      <CollapsibleTrigger
        render={<Button variant="ghost" size="sm" className="group/files -my-1.5 -ml-3 font-normal tabular-nums" />}
      >
        {joined(
          m.info_file_count({ count: resources.length, shown: formatCount(resources.length) }),
          formatBytes(resources.reduce((sum, { size }) => sum + size, 0)),
        )}
        <ChevronDownIcon
          data-icon="inline-end"
          className="transition-transform group-data-panel-open/files:rotate-180 motion-reduce:transition-none"
        />
      </CollapsibleTrigger>
      <CollapsibleContent className="pt-2">{list}</CollapsibleContent>
    </Collapsible>
  )
}

/** What shows, in short: how large its picture is, its format, and the size of its file where no list says it. */
function shownFacts(asset: Asset): string {
  const rendering = asset.edit?.rendering
  const { width, height } = rendering ?? asset
  const [only, ...others] = asset.resources
  const file = shownResource(asset)
  return joined(
    width && height && m.info_pixels({ width, height }),
    file && !rendering && formatName({ mimeType: file.mimeType, raw: false }),
    rendering ? formatBytes(rendering.size) : only && others.length === 0 && formatBytes(only.size),
  )
}

const joined = (...parts: (string | false | 0 | null | undefined)[]) => parts.filter(Boolean).join(' · ')

const EDIT_STATES: Record<EditStateName, () => string> = {
  pending: m.info_edit_pending,
  ready: m.info_edit_ready,
  failed: m.info_edit_failed,
}

function EditState({ asset, state, onHistory }: { asset: Asset; state: EditStateName; onHistory: () => void }) {
  const edits = usePhotoEdits()
  // The photo shows as edited once this browser has drawn it.
  const drawn = useDrawnEdit(asset.id)
  return (
    <WayBack pending={edits.pending} onReset={() => edits.reset(asset.id)} onHistory={onHistory}>
      {EDIT_STATES[drawn ? 'ready' : state]()}
    </WayBack>
  )
}

const TRIM_STATES: Record<EditStateName, (inputs: { start: string; end: string; whole: string }) => string> = {
  pending: m.info_trim_pending,
  ready: m.info_trim_ready,
  failed: m.info_trim_failed,
}

function TrimState({ asset, trim, onHistory }: { asset: Asset; trim: AssetTrim; onHistory: () => void }) {
  const trims = useVideoTrims()
  return (
    <WayBack pending={trims.pending} onReset={() => trims.reset(asset.id)} onHistory={onHistory}>
      {TRIM_STATES[trim.state]({
        start: formatTenths(trim.startMs),
        end: formatTenths(trim.endMs),
        whole: formatTenths(shownResource(asset)?.durationMs ?? trim.endMs),
      })}
    </WayBack>
  )
}

/** What an edit does, its history and how to take it off. */
function WayBack({
  pending,
  onReset,
  onHistory,
  children,
}: {
  pending: boolean
  onReset: () => Promise<boolean>
  onHistory: () => void
  children: string
}) {
  return (
    <>
      <span className="text-pretty">{children}</span>
      <div className="flex flex-col items-start gap-1">
        <LeadingText icon={HistoryIcon} onClick={onHistory}>
          {m.history_title()}
        </LeadingText>
        <Button
          variant="ghost"
          size="sm"
          className="-ml-2"
          disabled={pending}
          onClick={async ({ currentTarget }) => {
            // The button goes with the edit; the keys of the viewer need the focus to stay in it.
            const viewer = currentTarget.closest<HTMLElement>('[role="dialog"]')
            if (await onReset()) viewer?.focus()
          }}
        >
          <Undo2Icon data-icon="inline-start" />
          {m.info_edit_reset()}
        </Button>
      </div>
    </>
  )
}

/** A fact with its icon; the icon stands for what kind it is, and `term` says so to a screen reader. */
function Entry({
  icon: Icon,
  term,
  action,
  children,
}: {
  icon: LucideIcon
  term: string
  action?: React.ReactNode
  children: React.ReactNode
}) {
  return (
    <div className="flex items-start gap-3">
      <dt className="flex h-5 items-center">
        <Icon aria-hidden className="size-4 text-muted-foreground" />
        <span className="sr-only">{term}</span>
      </dt>
      <dd className="flex min-w-0 flex-1 items-start justify-between gap-2">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">{children}</div>
        {action}
      </dd>
    </div>
  )
}

function EditButton({
  label,
  shortcut,
  icon: Icon = PencilIcon,
  onClick,
}: {
  label: string
  shortcut: string
  icon?: LucideIcon
  onClick: () => void
}) {
  return (
    <IconButton size="icon-sm" label={label} shortcut={shortcut} className="-mt-1.5" onClick={onClick}>
      <Icon />
    </IconButton>
  )
}

function Main({ children }: { children: React.ReactNode }) {
  return <span className="font-medium">{children}</span>
}

function Detail({ children }: { children: React.ReactNode }) {
  return <span className="text-xs text-pretty text-muted-foreground">{children}</span>
}

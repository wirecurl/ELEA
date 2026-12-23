import { useQuery } from '@tanstack/react-query'
import { DownloadIcon, HistoryIcon, type LucideIcon, PencilIcon, Undo2Icon, UserPlusIcon, XIcon } from 'lucide-react'

import { usePhotoEdits } from '@/components/photo-edit/use-photo-edits'
import { Button, buttonVariants } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { librariesQuery, originalUrl } from '@/lib/api/endpoints'
import type { Asset, CaptureSource, EditState as EditStateName } from '@/lib/api/schema.gen'
import {
  formatBytes,
  formatCoordinates,
  formatDateTime,
  formatMoment,
  formatOffset,
  formatPlace,
  formatWallClock,
} from '@/lib/format'
import { m } from '@/paraglide/messages'

import { Caption } from './caption'
import { Faces } from './faces'
import { resourceName, roleName } from './resource'

const SOURCES: Record<CaptureSource, () => string> = {
  offset: m.capture_source_offset,
  gps: m.capture_source_gps,
  local: m.capture_source_local,
  client: m.capture_source_client,
}

/** The camera as people call it: the model alone when it already names the maker. */
function cameraName(make: string | null | undefined, model: string | null | undefined): string | undefined {
  if (make && model) return model.toLowerCase().startsWith(make.toLowerCase()) ? model : `${make} ${model}`
  return model ?? make ?? undefined
}

/** When, where and with what an asset was taken, which library it is in, and its files to download. */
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
        <Button variant="ghost" size="icon" aria-label={m.ui_close()} onClick={onClose}>
          <XIcon />
        </Button>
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
  const camera = cameraName(asset.camera?.make, asset.camera?.model)

  return (
    <div className="flex flex-col gap-4 px-5 pt-2 pb-6 text-sm">
      <Caption asset={asset} />
      <dl className="flex flex-col gap-4">
        {(asset.faces.length > 0 || onPlaceFace) && (
          <Entry
            term={m.info_people()}
            action={
              onPlaceFace && (
                <EditButton label={m.face_add()} shortcut="P" icon={UserPlusIcon} onClick={() => onPlaceFace()} />
              )
            }
          >
            <Faces key={asset.id} asset={asset} onMove={(faceId) => onPlaceFace?.(faceId)} onMark={onMarkFace} />
          </Entry>
        )}
        <Entry
          term={m.info_taken()}
          action={<EditButton label={m.action_correct_time()} shortcut="T" onClick={onCorrectTime} />}
        >
          {asset.capture ? (
            <>
              <span>{formatWallClock(asset.capture.local)}</span>
              <Detail>
                {[
                  typeof asset.capture.offsetSeconds === 'number' && formatOffset(asset.capture.offsetSeconds),
                  // A corrected time comes from a person.
                  !asset.captureCorrection && SOURCES[asset.capture.source](),
                ]
                  .filter(Boolean)
                  .join(' · ')}
              </Detail>
            </>
          ) : (
            <>
              <span>{m.info_no_capture_time()}</span>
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
        {asset.edit && (
          <Entry term={m.info_edit()} action={<EditButton label={m.action_edit()} shortcut="E" onClick={onEdit} />}>
            <EditState asset={asset} state={asset.edit.state} onHistory={onHistory} />
          </Entry>
        )}
        {(camera || asset.camera?.lens) && (
          <Entry term={m.info_camera()}>
            {camera && <span>{camera}</span>}
            {asset.camera?.lens && <Detail>{asset.camera.lens}</Detail>}
          </Entry>
        )}
        {asset.width && asset.height && (
          <Entry term={m.info_dimensions()}>{m.info_pixels({ width: asset.width, height: asset.height })}</Entry>
        )}
        <Entry
          term={m.info_location()}
          action={<EditButton label={m.action_correct_location()} shortcut="L" onClick={onCorrectLocation} />}
        >
          {asset.place && <span>{formatPlace(asset.place)}</span>}
          {asset.location ? (
            <Detail>
              <span className="tabular-nums">
                {formatCoordinates(asset.location.latitude, asset.location.longitude)}
              </span>
            </Detail>
          ) : (
            <span>{m.correct_location_none()}</span>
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
        {libraryName && (
          <Entry term={m.info_library()}>
            <span>{libraryName}</span>
            <Detail>{m.info_contributor({ name: asset.contributor.name })}</Detail>
          </Entry>
        )}
        <Entry term={m.info_files()}>
          <ul className="flex flex-col gap-2">
            {asset.resources.map((resource) => (
              <li key={resource.id} className="flex items-center gap-2">
                <div className="flex min-w-0 flex-1 flex-col">
                  <span className="truncate">{resourceName(resource)}</span>
                  <Detail>
                    {[
                      roleName(resource.role),
                      formatBytes(resource.size),
                      resource.width && resource.height
                        ? m.info_pixels({ width: resource.width, height: resource.height })
                        : undefined,
                    ]
                      .filter(Boolean)
                      .join(' · ')}
                  </Detail>
                </div>
                <a
                  href={originalUrl(asset.id, resource.id)}
                  download
                  aria-label={m.info_download_file({ name: resourceName(resource) })}
                  className={buttonVariants({ variant: 'ghost', size: 'icon' })}
                >
                  <DownloadIcon />
                </a>
              </li>
            ))}
          </ul>
        </Entry>
      </dl>
    </div>
  )
}

const EDIT_STATES: Record<EditStateName, () => string> = {
  pending: m.info_edit_pending,
  ready: m.info_edit_ready,
  failed: m.info_edit_failed,
}

function EditState({ asset, state, onHistory }: { asset: Asset; state: EditStateName; onHistory: () => void }) {
  const edits = usePhotoEdits()
  const rendering = asset.edit?.rendering
  return (
    <>
      <span>{EDIT_STATES[state]()}</span>
      {rendering && (
        <Detail>
          {[formatBytes(rendering.size), m.info_pixels({ width: rendering.width, height: rendering.height })].join(
            ' · ',
          )}
        </Detail>
      )}
      <div className="mt-1 flex flex-wrap gap-1.5">
        <Button variant="outline" size="sm" onClick={onHistory}>
          <HistoryIcon data-icon="inline-start" />
          {m.history_title()}
        </Button>
        <Button
          variant="outline"
          size="sm"
          disabled={edits.pending}
          onClick={async ({ currentTarget }) => {
            // The button goes with the edit; the keys of the viewer need the focus to stay in it.
            const viewer = currentTarget.closest<HTMLElement>('[role="dialog"]')
            if (await edits.reset(asset.id)) viewer?.focus()
          }}
        >
          <Undo2Icon data-icon="inline-start" />
          {m.info_edit_reset()}
        </Button>
      </div>
    </>
  )
}

function Entry({ term, action, children }: { term: string; action?: React.ReactNode; children: React.ReactNode }) {
  return (
    <div className="flex flex-col gap-0.5">
      <dt className="text-xs font-medium text-muted-foreground">{term}</dt>
      <dd className="flex items-start justify-between gap-2">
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
    <Tooltip>
      <TooltipTrigger
        render={
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label={label}
            aria-keyshortcuts={shortcut}
            className="-mt-1.5"
            onClick={onClick}
          />
        }
      >
        <Icon />
      </TooltipTrigger>
      <TooltipContent>{`${label} (${shortcut})`}</TooltipContent>
    </Tooltip>
  )
}

function Detail({ children }: { children: React.ReactNode }) {
  return <span className="text-muted-foreground">{children}</span>
}

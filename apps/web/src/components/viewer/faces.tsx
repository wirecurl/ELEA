import { Link } from '@tanstack/react-router'
import { CheckIcon, EllipsisIcon, PencilIcon, XIcon } from 'lucide-react'
import { useEffect, useState } from 'react'

import { Face } from '@/components/people/face'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import type { Asset, AssetFace } from '@/lib/api/schema.gen'
import { inReadingOrder, isCutAway } from '@/lib/face-tags'
import { formatCount } from '@/lib/format'
import { personName } from '@/lib/people'
import { m } from '@/paraglide/messages'

import { FaceDialog, FaceMenu } from './face-actions'
import { faceActionsLabel, useFaceActions } from './use-face-actions'

/** A photo of a crowd has more faces than anybody wants to name; those nobody knows wait behind a button. */
const UNKNOWN_SHOWN = 3

/**
 * The people an asset shows, for naming, correcting and answering who somebody may be. Those with a name whom an edit
 * cut away are still in the photo and come last; nobody can say who the others were.
 */
export function Faces({
  asset,
  onMove,
  onMark,
}: {
  asset: Asset
  onMove: (faceId: string) => void
  /** Told which face is pointed at or has the focus, and nothing once none is. */
  onMark: (faceId: string | undefined) => void
}) {
  const [all, setAll] = useState(false)
  // Closed under the mouse, the list is not told that it left.
  useEffect(() => () => onMark(undefined), [onMark])
  const seen = asset.faces.filter((face) => !isCutAway(face))
  const positions = inReadingOrder(seen)
  const known = seen.filter((face) => face.person?.name != null || face.suggestion != null)
  const unknown = seen.filter((face) => !known.includes(face))
  const away = asset.faces.filter((face) => isCutAway(face) && face.person?.name != null)
  const shown = all ? unknown : unknown.slice(0, UNKNOWN_SHOWN)
  if (seen.length + away.length === 0) return <span className="text-muted-foreground">{m.info_people_none()}</span>
  return (
    <>
      <ul className="flex flex-col gap-2 pt-1">
        {[...known, ...shown, ...away].map((face) => (
          <FaceRow
            key={face.id}
            face={face}
            asset={asset}
            position={{
              position: formatCount(positions.indexOf(face) + 1),
              count: formatCount(positions.length),
            }}
            onMove={onMove}
            onMark={onMark}
          />
        ))}
      </ul>
      {unknown.length > shown.length && (
        <Button variant="ghost" size="sm" className="self-start" onClick={() => setAll(true)}>
          {m.faces_more({
            count: unknown.length - shown.length,
            shown: formatCount(unknown.length - shown.length),
          })}
        </Button>
      )}
    </>
  )
}

function FaceRow({
  face,
  asset,
  position,
  onMove,
  onMark,
}: {
  face: AssetFace
  asset: Asset
  position: { position: string; count: string }
  onMove: (faceId: string) => void
  onMark: (faceId: string | undefined) => void
}) {
  const actions = useFaceActions(face)
  const { name, suggestion, pending, assign, reject } = actions
  const [asking, setAsking] = useState(false)
  // What it is cut out by: its place, and which way round the picture is.
  const cutOut = [asset.edit?.rendering?.geometryId, face.left, face.top, face.width, face.height].join()
  return (
    <li
      className="flex items-center gap-3"
      onPointerEnter={() => onMark(face.id)}
      onPointerLeave={() => onMark(undefined)}
      onFocus={() => onMark(face.id)}
      onBlur={() => onMark(undefined)}
    >
      <Face id={face.id} version={cutOut} className="size-10" />
      <div className="min-w-0 flex-1">
        {face.person && name !== undefined ? (
          <Link
            to="/people/$personId"
            params={{ personId: face.person.id }}
            className="line-clamp-2 rounded-sm font-medium break-words outline-none hover:underline focus-visible:ring-3 focus-visible:ring-ring"
          >
            {name}
          </Link>
        ) : suggestion ? (
          <span className="line-clamp-2 break-words">{m.people_is_this({ name: personName(suggestion) })}</span>
        ) : (
          <Button variant="ghost" size="sm" className="-ml-3" onClick={() => setAsking(true)}>
            <PencilIcon data-icon="inline-start" />
            {m.person_add_name()}
          </Button>
        )}
        {isCutAway(face) && <p className="text-muted-foreground">{m.face_cut_away()}</p>}
      </div>
      {suggestion && (
        <>
          <Button
            variant="outline"
            size="icon"
            disabled={pending}
            aria-label={m.face_yes({ name: personName(suggestion) })}
            onClick={() => void assign(suggestion)}
          >
            <CheckIcon />
          </Button>
          <Button
            variant="outline"
            size="icon"
            disabled={pending}
            aria-label={m.person_not_named({ name: personName(suggestion) })}
            onClick={() => reject(suggestion)}
          >
            <XIcon />
          </Button>
        </>
      )}
      <DropdownMenu>
        <DropdownMenuTrigger
          render={<Button variant="ghost" size="icon" aria-label={faceActionsLabel(actions, position)} />}
        >
          <EllipsisIcon />
        </DropdownMenuTrigger>
        <FaceMenu actions={actions} onAsk={() => setAsking(true)} onMove={onMove} align="end" />
      </DropdownMenu>
      <FaceDialog face={face} libraryId={asset.libraryId} open={asking} onOpenChange={setAsking} />
    </li>
  )
}

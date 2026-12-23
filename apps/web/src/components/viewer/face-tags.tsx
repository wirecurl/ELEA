import { Toolbar } from '@base-ui/react/toolbar'
import { cn } from 'cn'
import {
  type CSSProperties,
  type ReactElement,
  type ReactNode,
  type RefCallback,
  useCallback,
  useMemo,
  useState,
} from 'react'

import { EntryContextMenu } from '@/components/entry-menus'
import { MENU_WIDTH, MenuEntries } from '@/components/menu-entries'
import { DropdownMenu, DropdownMenuContent, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import type { Asset, AssetFace } from '@/lib/api/schema.gen'
import { type Box, inReadingOrder, isCutAway, onPhoto, placeTags, type Size, tagBeside, within } from '@/lib/face-tags'
import { formatCount } from '@/lib/format'
import { personName } from '@/lib/people'
import { m } from '@/paraglide/messages'

import { FaceDialog } from './face-dialog'
import { faceEntries } from './face-entries'
import { type FaceActions, useFaceActions } from './use-face-actions'

/** The photo as the viewer shows it, in CSS pixels of the stage around it. */
export interface ShownPhoto {
  photo: Box
  stage: Size
  /** Whether it eases to where it is, as after a zoom key, rather than following a gesture. */
  eased: boolean
}

/** The strips at the top and the foot of the stage where the viewer's controls float over the photo. */
const CONTROLS = 64
/** The room between a tag and the side of the stage. */
const MARGIN = 8
/** The smallest side of what can be pointed at. */
const TARGET = 24

const LABEL =
  'block max-w-40 truncate rounded-full bg-scrim px-2.5 py-1 text-xs font-medium text-scrim-foreground shadow-sm backdrop-blur-sm pointer-coarse:py-2 pointer-coarse:text-sm'
/** As the photo eases, in `surface.tsx`. */
const EASED = 'transition-[left,top,width,height] duration-300'

const nameOf = (face: AssetFace) => face.person?.name ?? undefined

/** What a tag says; a face nobody named asks for a name. */
function textOf(face: AssetFace): string {
  const name = nameOf(face)
  if (name !== undefined) return name
  return face.suggestion ? m.people_is_this({ name: personName(face.suggestion) }) : m.person_add_name()
}

/** Those with a name first, then those to confirm. */
const rankOf = (face: AssetFace) => (nameOf(face) !== undefined ? 0 : face.suggestion ? 1 : 2)

/** The frame of a face in the stage; what the server found may reach beyond the edge of the photo. */
const frameOf = (face: AssetFace, { photo }: ShownPhoto) => within(onPhoto(face, photo), photo)

/** The part of the stage tags go into: where the photo is, clear of the controls unless it is only under them. */
function boundsOf({ photo, stage }: ShownPhoto): Box | undefined {
  const visible = within(photo, { left: 0, top: 0, ...stage })
  return (
    visible &&
    (within(visible, {
      left: MARGIN,
      top: CONTROLS,
      width: stage.width - 2 * MARGIN,
      height: stage.height - 2 * CONTROLS,
    }) ??
      visible)
  )
}

/** The frame of a face, light on dark so it shows on any photo; dashed around somebody without a name. */
function Frame({ face, style, className }: { face: AssetFace; style?: CSSProperties; className?: string }) {
  return (
    <span
      aria-hidden
      style={style}
      className={cn(
        'pointer-events-none absolute rounded-lg border border-scrim-foreground ring-1 ring-scrim',
        nameOf(face) === undefined && 'border-dashed',
        className,
      )}
    />
  )
}

/** The faces with a frame in the photo as it is shown, and those of them the stage shows. */
function framesIn(faces: readonly AssetFace[], shown: ShownPhoto) {
  const framed = faces.flatMap((face, index) => {
    const frame = frameOf(face, shown)
    return frame ? [{ face, index, frame }] : []
  })
  const visible = framed.filter(({ frame }) => within(frame, { left: 0, top: 0, ...shown.stage }) !== undefined)
  return { framed, visible }
}

/** The question who one of `faces` is, which stays while it closes. */
function useQuestion(asset: Asset, faces: readonly AssetFace[]) {
  const [asked, setAsked] = useState<{ id: string; open: boolean }>()
  const face = faces.find(({ id }) => id === asked?.id)
  return {
    ask: (id: string) => setAsked({ id, open: true }),
    dialog: face && asked && (
      <FaceDialog
        face={face}
        libraryId={asset.libraryId}
        open={asked.open}
        onOpenChange={(open) => setAsked({ ...asked, open })}
      />
    ),
  }
}

/** The size of each tag as it is laid out, by the id of its face. */
function useTagSizes() {
  const [sizes, setSizes] = useState<ReadonlyMap<string, Size>>(new Map())
  const onSize = useCallback((id: string, size: Size) => setSizes((current) => new Map(current).set(id, size)), [])
  return { sizes, onSize }
}

/** Reports the size of the element of the face `id`, also when its text or the font changes. */
const useMeasured = (id: string, onSize: (id: string, size: Size) => void): RefCallback<HTMLElement> =>
  useCallback(
    (element: HTMLElement | null) => {
      if (!element) return
      const observer = new ResizeObserver(() =>
        onSize(id, { width: element.offsetWidth, height: element.offsetHeight }),
      )
      observer.observe(element)
      return () => observer.disconnect()
    },
    [id, onSize],
  )

/** Who is where in the photo: a frame around each face with a tag that opens what can be done about it. */
export function FaceTags({
  asset,
  shown,
  onMove,
}: {
  asset: Asset
  shown: ShownPhoto
  onMove: (faceId: string) => void
}) {
  const { sizes, onSize } = useTagSizes()
  const faces = useMemo(() => inReadingOrder(asset.faces.filter((face) => !isCutAway(face))), [asset.faces])
  const question = useQuestion(asset, faces)
  const bounds = boundsOf(shown)
  const { framed, visible } = framesIn(faces, shown)
  const tagged = visible.map(({ face, frame }) => ({
    id: face.id,
    frame,
    tag: sizes.get(face.id) ?? { width: 0, height: 0 },
    rank: rankOf(face),
  }))
  const placed = bounds ? placeTags(tagged, bounds) : new Map<string, Box>()
  // A small face in front of or behind a large one stays within reach; tags are over all frames.
  const bySize = visible.toSorted((one, other) => areaOf(other.frame) - areaOf(one.frame)).map(({ face }) => face.id)

  if (!bounds || faces.length === 0) return null
  return (
    <>
      {framed.map(({ face, frame }) => (
        <Frame key={face.id} face={face} style={frame} className={shown.eased ? EASED : undefined} />
      ))}
      <Toolbar.Root data-face-tags data-viewer-control aria-label={m.face_tags()}>
        {visible.map(({ face, index, frame }) => (
          <Tag
            key={face.id}
            face={face}
            position={{ position: formatCount(index + 1), count: formatCount(faces.length) }}
            frame={frame}
            tag={placed.get(face.id)}
            beside={tagBeside(frame, sizes.get(face.id) ?? { width: 0, height: 0 }, bounds)}
            layer={placed.has(face.id) ? visible.length : bySize.indexOf(face.id)}
            eased={shown.eased}
            onSize={onSize}
            onAsk={() => question.ask(face.id)}
            onMove={onMove}
          />
        ))}
      </Toolbar.Root>
      {/* Outside the toolbar, which would take the arrow keys of the dialog for its own. */}
      {question.dialog}
    </>
  )
}

const areaOf = ({ width, height }: Size) => width * height

/**
 * `render` is the tag, a button that opens the menu of its face. A right click on it opens the same menu, not that of
 * the photo under it.
 */
function TagMenu({
  actions,
  onAsk,
  onMove,
  render,
  children,
}: {
  actions: FaceActions
  onAsk: () => void
  onMove: (faceId: string) => void
  render: ReactElement
  children: ReactNode
}) {
  const groups = faceEntries(actions, { onAsk, onMove })
  return (
    <DropdownMenu>
      <EntryContextMenu groups={groups} render={render}>
        {children}
      </EntryContextMenu>
      <DropdownMenuContent align="center" className={MENU_WIDTH}>
        <MenuEntries kind="dropdown" groups={groups} />
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

function Tag({
  face,
  position,
  frame,
  tag,
  beside,
  layer,
  eased,
  onSize,
  onAsk,
  onMove,
}: {
  face: AssetFace
  position: { position: string; count: string }
  frame: Box
  /** Where the tag is; without room for it the frame is the button, and shows the tag `beside` it when asked. */
  tag: Box | undefined
  beside: Box
  layer: number
  eased: boolean
  onSize: (id: string, size: Size) => void
  onAsk: () => void
  onMove: (faceId: string) => void
}) {
  const actions = useFaceActions(face)
  const measured = useMeasured(face.id, onSize)
  const text = textOf(face)
  const button = tag ?? atLeast(frame, TARGET)
  return (
    <TagMenu
      actions={actions}
      onAsk={onAsk}
      onMove={onMove}
      render={
        <Toolbar.Button
          render={<DropdownMenuTrigger />}
          aria-label={rankOf(face) === 2 ? m.face_tag_unnamed(position) : text}
          style={{ ...button, zIndex: layer }}
          className={cn(
            'group/tag pointer-events-auto absolute animate-in rounded-full outline-none fade-in-0 hover:z-50! focus-visible:z-50! data-popup-open:z-50!',
            tag
              ? 'focus-visible:ring-3 focus-visible:ring-ring'
              : 'rounded-lg hover:ring-2 hover:ring-scrim-foreground focus-visible:ring-3 focus-visible:ring-ring data-popup-open:ring-2 data-popup-open:ring-scrim-foreground',
            eased && EASED,
          )}
        />
      }
    >
      <span
        ref={measured}
        style={tag ? undefined : { left: beside.left - button.left, top: beside.top - button.top }}
        className={cn(
          LABEL,
          'w-max',
          tag
            ? 'group-hover/tag:underline'
            : 'pointer-events-none absolute opacity-0 transition-opacity group-hover/tag:opacity-100 group-focus-visible/tag:opacity-100 group-data-popup-open/tag:opacity-100',
        )}
      >
        {text}
      </span>
    </TagMenu>
  )
}

/** `box` grown around its middle until no side is shorter than `side`. */
function atLeast(box: Box, side: number): Box {
  const [width, height] = [Math.max(box.width, side), Math.max(box.height, side)]
  return { left: box.left - (width - box.width) / 2, top: box.top - (height - box.height) / 2, width, height }
}

/**
 * The faces of a photo while their names are not shown: the mouse over one brings up its frame and its tag, and so does
 * pointing at it in the info, whose face is `marked`. The info has the same for keyboards and touch.
 */
export function FaceHints({
  asset,
  shown,
  marked,
  onMove,
}: {
  asset: Asset
  shown: ShownPhoto
  marked: string | undefined
  onMove: (faceId: string) => void
}) {
  const { sizes, onSize } = useTagSizes()
  const question = useQuestion(asset, asset.faces)
  const bounds = boundsOf(shown)
  if (!bounds) return null
  return (
    <>
      {framesIn(asset.faces, shown)
        .visible.toSorted((one, other) => areaOf(other.frame) - areaOf(one.frame))
        .map(({ face, frame }) => (
          <Hint
            key={face.id}
            face={face}
            frame={frame}
            beside={tagBeside(frame, sizes.get(face.id) ?? { width: 0, height: 0 }, bounds)}
            marked={face.id === marked}
            onSize={onSize}
            onAsk={() => question.ask(face.id)}
            onMove={onMove}
          />
        ))}
      {question.dialog}
    </>
  )
}

function Hint({
  face,
  frame,
  beside,
  marked,
  onSize,
  onAsk,
  onMove,
}: {
  face: AssetFace
  frame: Box
  beside: Box
  marked: boolean
  onSize: (id: string, size: Size) => void
  onAsk: () => void
  onMove: (faceId: string) => void
}) {
  const actions = useFaceActions(face)
  const measured = useMeasured(face.id, onSize)
  return (
    <div
      data-face-hint
      data-marked={marked ? '' : undefined}
      style={frame}
      className="group/hint pointer-events-auto absolute opacity-0 transition-opacity group-data-[controls=shown]/viewer:hover:z-50 group-data-[controls=shown]/viewer:hover:opacity-100 has-data-popup-open:z-50 has-data-popup-open:opacity-100 data-marked:z-50 data-marked:opacity-100"
    >
      <Frame face={face} className="inset-0" />
      {/* Only the tag is a button: on the face itself, a double click zooms and a drag moves the photo. */}
      <div
        data-viewer-control
        style={{ left: beside.left - frame.left, top: beside.top - frame.top }}
        className="pointer-events-none absolute w-max group-hover/hint:pointer-events-auto"
      >
        <TagMenu
          actions={actions}
          onAsk={onAsk}
          onMove={onMove}
          render={
            <DropdownMenuTrigger
              ref={measured}
              tabIndex={-1}
              // Grown over the gap to the frame, so the mouse gets from one to the other.
              className="relative block outline-none after:absolute after:-inset-2 hover:underline"
            />
          }
        >
          <span className={LABEL}>{textOf(face)}</span>
        </TagMenu>
      </div>
    </div>
  )
}

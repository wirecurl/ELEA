import { cn } from 'cn'
import { type KeyboardEvent, type PointerEvent, useRef, useState } from 'react'

import type { RetouchSpot } from '@/lib/api/schema.gen'
import { maskMap } from '@/lib/mask-shape'
import { cropOf, type Draft, type Size, turnedSize } from '@/lib/photo-edit'
import { type Point, svgPoints } from '@/lib/projection'
import { inPhoto, middleOf, movedStroke, offStroke, outlineOf, sourceOf, strokeOf } from '@/lib/retouch/shape'
import { m } from '@/paraglide/messages'

import { ARROWS } from './crop-frame'
import { EDITOR_KEYS } from './editor-shortcuts'
import { Line, SLOP, TOGETHER_MS } from './mask-frame'
import { useLetGo } from './use-let-go'
import type { Spots } from './use-spots'

/** How close to a mark a pointer takes it, in pixels of the screen. */
const NEAR = 10
const NEAR_TOUCH = 20
/** How far a mouse goes before that is more than a click. */
const MOUSE_SLOP = 3
/** How wide the dots are, and the handle of a source: smaller where it would hide all of that. */
const DOT = 10
const HANDLES = [8, 18] as const
/** How far from its handle the arrow of a source begins, how long it is at least and how large its tip. */
const ARROW_GAP = 3
const ARROW_LEAST = 8
const ARROW_TIP = 5

type Place = readonly number[]

/** What a pointer has hold of. */
type Grip =
  { kind: 'paper'; dot: number } | { kind: 'stroke'; spot: RetouchSpot } | { kind: 'source'; spot: RetouchSpot }

/** What a pointer that is down does. */
interface Drag {
  pointer: number
  since: number
  grip: Grip
  /** Where it went down on the screen and in the photo. */
  x: number
  y: number
  from: Place
  /** Where it was since. */
  path: Place[]
  /** Whether it has not gone far enough yet to be more than a tap. */
  waits: boolean
}

function wayOf([fromX, fromY]: Place, path: readonly Place[]): Place {
  const [x, y] = path.at(-1) ?? [fromX, fromY]
  return [x - fromX, y - fromY]
}

/**
 * Lies over the photo, where a tap sets a spot and a drag sets a stroke. The chosen one has its outline and that of its
 * source, which can be dragged; the others are dots, of which a tap chooses one.
 */
export function SpotLayer({
  tool,
  draft,
  size,
  scale,
  corner,
}: {
  tool: Spots
  draft: Draft
  size: Size
  scale: number
  /** Where the frame of the crop begins here, whose pixels are `scale` of the screen each. */
  corner: { left: number; top: number }
}) {
  const { spots, chosen, waiting, shown } = tool
  const drag = useRef<Drag>(undefined)
  const ring = useRef<SVGSVGElement>(null)
  // The stroke while it is drawn, and where the chosen spot is while it is dragged.
  const [drawn, setDrawn] = useState<readonly Place[]>()
  const [moved, setMoved] = useState<number[][]>()
  const letGo = () => {
    drag.current = undefined
    setDrawn(undefined)
    setMoved(undefined)
  }
  useLetGo(letGo)

  const map = maskMap(draft, size)
  const crop = cropOf(draft, size)
  const frame = turnedSize(size, draft.quarterTurns)
  const isInCrop = ({ x, y }: Point) =>
    x >= crop.left && y >= crop.top && x <= crop.left + crop.width && y <= crop.top + crop.height
  const onScreen = (place: Place): Point => {
    const { x, y } = map.toFrame(place)
    return { x: corner.left + x * scale, y: corner.top + y * scale }
  }
  const pixelsAt = (point: Point) => map.scaleAt(point) * scale

  const spot: RetouchSpot | undefined = spots[chosen]
  const changing = spot && waiting.find(({ replaces }) => replaces === spot)
  const marks = spots.map((each) => middleOf(each, (place) => isInCrop(map.toFrame(place))))
  const mark = moved || (changing && !changing.patches) ? undefined : marks[chosen]
  const source = mark && onScreen([mark.place[0] + mark.from[0], mark.place[1] + mark.from[1]])

  const markRadius = mark ? shown.radius * pixelsAt(map.toFrame(mark.place)) : 0
  const handle = Math.min(Math.max(markRadius, HANDLES[0]), HANDLES[1])

  const at = ({ clientX, clientY }: { clientX: number; clientY: number }, element: Element) => {
    const { left, top } = element.getBoundingClientRect()
    const [x, y] = [clientX - left, clientY - top]
    const point = { x: (x - corner.left) / scale, y: (y - corner.top) / scale }
    return { x, y, place: map.toPhoto(point), pixels: pixelsAt(point), isInCrop: isInCrop(point) }
  }
  const gripAt = ({ x, y, place, pixels }: ReturnType<typeof at>, near: number): Grip => {
    if (!tool.shows) return { kind: 'paper', dot: -1 }
    if (spot) {
      const isOn = (points: readonly Place[]) => offStroke(place, points) < Math.max(spot.radius, near / pixels)
      const isOnHandle = source && Math.hypot(source.x - x, source.y - y) < near
      if (isOnHandle || spot.pieces.some((piece) => isOn(sourceOf(piece)))) return { kind: 'source', spot }
      if (isOn(strokeOf(spot))) return { kind: 'stroke', spot }
    }
    const far = marks.map((each) => {
      if (!each) return Infinity
      const dot = onScreen(each.place)
      return Math.hypot(dot.x - x, dot.y - y)
    })
    const nearest = Math.min(...far)
    return { kind: 'paper', dot: nearest < near ? far.indexOf(nearest) : -1 }
  }
  /** Tells what the pointer would do here: over the bare photo by a ring as large as the next spot. */
  const follow = (event: PointerEvent<HTMLElement>) => {
    const { currentTarget: element, pointerType } = event
    if (!ring.current || pointerType === 'touch') return
    const here = at(event, element)
    const grip = drag.current?.grip ?? gripAt(here, NEAR)
    const isOverDot = grip.kind === 'paper' && grip.dot >= 0 && !drag.current
    const isFree = grip.kind === 'paper' && !isOverDot && here.isInCrop
    element.style.cursor = isFree ? 'none' : isOverDot ? 'pointer' : grip.kind === 'paper' ? 'default' : 'move'
    const radius = shown.radius * here.pixels
    const { style } = ring.current
    style.visibility = isFree ? 'visible' : 'hidden'
    style.translate = `${here.x - radius}px ${here.y - radius}px`
    style.width = `${2 * radius}px`
    style.height = `${2 * radius}px`
  }
  const goOn = ({ grip, from, path }: Drag, places: readonly Place[]) => {
    path.push(...places)
    const way = wayOf(from, path)
    if (grip.kind === 'paper') setDrawn([...path])
    else if (grip.kind === 'source') tool.moveSource(grip.spot, way)
    else setMoved(movedStroke(strokeOf(grip.spot), way, size))
  }
  const end = (event: PointerEvent) => {
    const { grip, from, path, waits, since, pointer } = drag.current ?? {}
    if (!grip || !from || !path || pointer !== event.pointerId) return
    letGo()
    // It would lie on what was just set.
    if (ring.current) ring.current.style.visibility = 'hidden'
    // A second finger took it away, which means that this was to be nothing unless it had long begun.
    const isTaken = event.type === 'lostpointercapture' && (waits || event.timeStamp - (since ?? 0) < TOGETHER_MS)
    if (grip.kind === 'source') {
      if (waits) return
      if (isTaken) tool.moveSource(grip.spot, [0, 0])
      tool.settleSource()
    } else if (isTaken) return
    else if (grip.kind === 'stroke') {
      if (!waits) tool.move(movedStroke(strokeOf(grip.spot), wayOf(from, path), size))
    } else if (waits && grip.dot >= 0) tool.choose(grip.dot)
    else tool.add((waits ? [from] : path).map((place) => inPhoto(place, size)))
  }

  const keys = (index: number) => (event: KeyboardEvent) => {
    if (event.altKey || event.ctrlKey || event.metaKey) return
    const arrow = ARROWS.get(event.key)
    if (arrow) tool.nudge(...arrow, event.shiftKey)
    else if (event.key === EDITOR_KEYS.removeSpot && index < spots.length - 1) {
      letGo()
      tool.remove(index, true)
    } else return
    event.preventDefault()
    event.stopPropagation()
  }

  const lines = (points: readonly Place[], radius: number, looks: { dashed?: boolean; className?: string } = {}) =>
    outlineOf(points, radius).map((line, index) => <Line key={index} points={line.map(onScreen)} {...looks} />)
  const position = (place: Place) => {
    const { x, y } = map.toFrame(place)
    return m.edit_crop_position({
      left: Math.round((100 * x) / frame.width),
      top: Math.round((100 * y) / frame.height),
    })
  }
  const searched = waiting.filter((each) => each !== changing)
  const stroke = moved ?? changing?.points ?? (spot && strokeOf(spot))

  return (
    <div
      className="absolute inset-0 touch-none overflow-hidden"
      onPointerDown={(event) => {
        const here = at(event, event.currentTarget)
        if (event.button !== 0 || drag.current) return
        const grip = gripAt(here, event.pointerType === 'touch' ? NEAR_TOUCH : NEAR)
        // Beside the photo there is nothing to retouch.
        if (grip.kind === 'paper' && !here.isInCrop) return
        event.stopPropagation()
        event.currentTarget.setPointerCapture(event.pointerId)
        if (grip.kind !== 'paper') tool.keep()
        const { x, y, place } = here
        drag.current = {
          pointer: event.pointerId,
          since: event.timeStamp,
          grip,
          x,
          y,
          from: place,
          path: [place],
          waits: true,
        }
      }}
      onPointerMove={(event) => {
        const { currentTarget: element, nativeEvent } = event
        const now = drag.current
        if (now && now.pointer !== event.pointerId) return
        follow(event)
        if (!now) return
        const { x, y } = at(event, element)
        if (now.waits && Math.hypot(x - now.x, y - now.y) < (event.pointerType === 'touch' ? SLOP : MOUSE_SLOP)) return
        now.waits = false
        // A fast pointer went further between two frames than its last place tells.
        const events = nativeEvent.getCoalescedEvents?.() ?? []
        goOn(
          now,
          (events.length > 0 ? events : [nativeEvent]).map((each) => at(each, element).place),
        )
      }}
      onPointerUp={end}
      onLostPointerCapture={end}
      onPointerLeave={() => {
        if (ring.current) ring.current.style.visibility = 'hidden'
      }}
      onDoubleClick={(event) => event.stopPropagation()}
    >
      <svg aria-hidden className="pointer-events-none absolute inset-0 size-full overflow-visible fill-none">
        {searched.map(({ points, radius }, index) => (
          <g key={index} className="motion-safe:animate-pulse">
            <Trail points={points.map(onScreen)} width={2 * radius * pixelsAt(map.toFrame(points[0]))} />
            {lines(points, radius)}
          </g>
        ))}
        {drawn && <Trail points={drawn.map(onScreen)} width={2 * shown.radius * pixelsAt(map.toFrame(drawn[0]))} />}
        {tool.isSizing && !spot && (
          <Middle radius={shown.radius * pixelsAt({ x: crop.left + crop.width / 2, y: crop.top + crop.height / 2 })} />
        )}
        {tool.shows && stroke && (
          <g className={cn((changing ?? moved) && 'motion-safe:animate-pulse')}>{lines(stroke, shown.radius)}</g>
        )}
        {tool.shows && !tool.isSizing && spot && mark && source && (
          <>
            {spot.pieces.map((piece, index) => (
              <g key={index}>{lines(sourceOf(piece), shown.radius, { dashed: true })}</g>
            ))}
            <Arrow from={source} to={onScreen(mark.place)} gap={handle / 2 + ARROW_GAP} short={markRadius} />
          </>
        )}
      </svg>
      <svg
        ref={ring}
        aria-hidden
        className="pointer-events-none invisible absolute top-0 left-0 overflow-visible fill-none"
        viewBox="0 0 100 100"
        preserveAspectRatio="none"
      >
        <Circle cx={50} cy={50} r={50} />
      </svg>
      {!tool.isSizing &&
        marks.map((each, index) => {
          if (!each) return null
          const isChosen = index === chosen
          const place = [each.place[0] + each.from[0], each.place[1] + each.from[1]]
          // The chosen one has its handle where its source is.
          const isHandle = isChosen && source !== undefined
          const { x, y } = isHandle ? source : onScreen(each.place)
          return (
            <div
              key={index}
              role="slider"
              tabIndex={0}
              aria-label={m.edit_spot_name({ number: index + 1 })}
              aria-roledescription={m.edit_spot_handle()}
              aria-current={isChosen || undefined}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={Math.round((100 * map.toFrame(place).x) / frame.width)}
              aria-valuetext={m.edit_spot_source({ position: position(place) })}
              onFocus={() => {
                if (!isChosen) tool.choose(index)
              }}
              onKeyDown={keys(index)}
              className={cn(
                'group/spot pointer-events-none absolute -mt-5 -ml-5 flex size-10 items-center justify-center outline-none',
                !tool.shows && 'opacity-0 focus-visible:opacity-100',
              )}
              style={{ left: x, top: y }}
            >
              <span
                className="rounded-full bg-scrim-foreground shadow ring-1 ring-scrim group-focus-visible/spot:ring-3 group-focus-visible/spot:ring-ring"
                style={{ width: isHandle ? handle : DOT, height: isHandle ? handle : DOT }}
              />
            </div>
          )
        })}
    </div>
  )
}

/** What a stroke covers. */
function Trail({ points, width }: { points: readonly Point[]; width: number }) {
  return (
    <polyline
      // Of a single point nothing would show.
      points={svgPoints(points.length > 1 ? points : [points[0], points[0]])}
      strokeWidth={width}
      strokeLinecap="round"
      strokeLinejoin="round"
      className="stroke-scrim-foreground/40"
    />
  )
}

function Circle(place: { cx: number | string; cy: number | string; r: number }) {
  return (
    <>
      <circle {...place} vectorEffect="non-scaling-stroke" strokeWidth={3} className="stroke-scrim" />
      <circle {...place} vectorEffect="non-scaling-stroke" strokeWidth={1.5} className="stroke-scrim-foreground" />
    </>
  )
}

/** How large the next spot is, where nothing else tells. */
const Middle = ({ radius }: { radius: number }) => <Circle cx="50%" cy="50%" r={radius} />

/** Points from `gap` pixels beside a source to `short` before the spot that shows it. */
function Arrow({ from, to, gap, short }: { from: Point; to: Point; gap: number; short: number }) {
  const length = Math.hypot(to.x - from.x, to.y - from.y)
  const [right, down] = [(to.x - from.x) / length, (to.y - from.y) / length]
  const end = length - short
  if (!(end - gap >= ARROW_LEAST)) return null
  const along = (far: number, beside = 0) => ({
    x: from.x + far * right - beside * down,
    y: from.y + far * down + beside * right,
  })
  return (
    <>
      <Line points={[along(gap), along(end)]} />
      <Line points={[along(end - ARROW_TIP, -ARROW_TIP), along(end), along(end - ARROW_TIP, ARROW_TIP)]} />
    </>
  )
}

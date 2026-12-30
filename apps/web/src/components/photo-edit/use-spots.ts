import { useEffect, useEffectEvent, useMemo, useRef, useState } from 'react'

import type { RetouchPiece, RetouchSpot } from '@/lib/api/schema.gen'
import { maskMap } from '@/lib/mask-shape'
import type { Draft, Size } from '@/lib/photo-edit'
import type { Found } from '@/lib/retouch/module'
import { PatchSearch } from '@/lib/retouch/search'
import {
  middleOf,
  NEW_SPOT_SIZE,
  offStroke,
  radiusOfSize,
  sizeOfRadius,
  SPOT_SIZES,
  strokeOf,
  withPatchesMoved,
} from '@/lib/retouch/shape'
import { doFit, NO_SPOTS, POOR, roomBeside, tidySpot } from '@/lib/retouch/spots'
import { strokeAlong } from '@/lib/stroke'
import { toastError } from '@/lib/toast-error'

/** A stroke that patches are being looked for, one after the other. */
export interface Waiting {
  points: number[][]
  radius: number
  copies: boolean
  /** The spot that changes; without one it becomes another. */
  replaces?: RetouchSpot
  /** What that shows, which stays if it still can. */
  patches?: RetouchPiece[]
}

/** What there is to say about what was done last. */
export type SpotNotice = 'poor' | 'none' | 'full'

const NOBODY = -1

/** How far an arrow key moves a source, in parts of the longer side of the frame. */
const STEP = 0.002
const LONG_STEP = 0.02

/** What a stroke is to show. */
async function patchesFor(
  search: PatchSearch,
  { points, radius, copies, patches }: Waiting,
  others: readonly RetouchSpot[],
): Promise<Found | undefined> {
  const misfit = patches && (await search.misfit({ radius, copies, pieces: patches }, others))
  if (patches && misfit !== undefined) return { pieces: patches, misfit }
  return search.find({ points, radius, others })
}

/**
 * The spots of a photo as they are set and changed. What they are to show is looked for meanwhile, and only then are they
 * part of the draft, each change as one step.
 */
export function useSpots({
  image,
  size,
  draft,
  onSpots,
  onSettle,
}: {
  image: HTMLImageElement | undefined
  size: Size | undefined
  draft: Draft | undefined
  /** `subject` is what was changed: changes of the same thing in a row are one step. */
  onSpots: (spots: readonly RetouchSpot[], subject?: string) => void
  onSettle: () => void
}) {
  const [picked, setPicked] = useState({ index: NOBODY, byHand: false })
  const [next, setNext] = useState({ size: NEW_SPOT_SIZE, copies: false })
  /** The size while it is being chosen. */
  const [sizing, setSizing] = useState<number>()
  const asked = useRef<number>(undefined)
  const [shows, setShows] = useState(true)
  const [notice, setNotice] = useState<SpotNotice>()
  const [waiting, setWaiting] = useState<readonly Waiting[]>([])
  /** How often a source came to rest. */
  const [rests, setRests] = useState(0)

  const spots = draft?.retouch ?? NO_SPOTS
  const chosen = picked.index in spots ? picked.index : NOBODY
  const spot: RetouchSpot | undefined = spots[chosen]
  const changing = spot && waiting.find(({ replaces }) => replaces === spot)
  const radius = sizing === undefined ? (changing ?? spot)?.radius : radiusOfSize(sizing)
  const shown = {
    size: radius === undefined ? next.size : sizeOfRadius(radius),
    radius: radius ?? radiusOfSize(next.size),
    copies: spot ? (spot.copies ?? false) : next.copies,
  }

  const { width, height } = size ?? {}
  const search = useMemo(
    () => (image && width && height ? new PatchSearch(image, { width, height }) : undefined),
    [image, width, height],
  )
  useEffect(() => () => search?.end(), [search])

  const othersOf = (one: RetouchSpot | undefined) => spots.filter((other) => other !== one)
  const begin = useEffectEvent((held: PatchSearch, now: Waiting) => patchesFor(held, now, othersOf(now.replaces)))
  const end = useEffectEvent((done: Waiting, found: Found | undefined) => {
    setWaiting((held) => held.filter((each) => each !== done))
    const { replaces } = done
    const index = replaces ? spots.indexOf(replaces) : spots.length
    if (index < 0) return
    const list = found && spots.toSpliced(index, 1, tidySpot({ ...done, pieces: found.pieces }))
    if (!list || !doFit(list)) {
      setNotice(list ? 'full' : 'none')
      return
    }
    onSpots(list, replaces && `retouch.${index}.size`)
    onSettle()
    // Another may have been chosen meanwhile.
    if (!replaces && (chosen === NOBODY || !picked.byHand)) setPicked({ index, byHand: false })
    setNotice(found.misfit < POOR ? undefined : 'poor')
    // Its source can only be moved where it shows.
    if (found.misfit >= POOR) setShows(true)
  })
  const [first] = waiting
  useEffect(() => {
    if (!search || !first) return
    let isWanted = true
    begin(search, first).then(
      (found) => {
        if (isWanted) end(first, found)
      },
      (error: unknown) => {
        if (!isWanted) return
        setWaiting((held) => held.filter((each) => each !== first))
        toastError(error)
      },
    )
    return () => {
      isWanted = false
    }
  }, [search, first])

  const look = useEffectEvent(
    (held: PatchSearch) => spot && held.misfit(spot, othersOf(spot)).then((misfit) => ({ spot, misfit })),
  )
  const tell = useEffectEvent((seen: RetouchSpot, misfit: number | undefined) => {
    // An undo may have taken it away.
    if (spots.includes(seen)) setNotice(misfit !== undefined && misfit < POOR ? undefined : 'poor')
  })
  useEffect(() => {
    if (!search || rests === 0) return
    let isWanted = true
    look(search)?.then(
      ({ spot: seen, misfit }) => {
        if (isWanted) tell(seen, misfit)
      },
      // It only is not said then.
      () => {},
    )
    return () => {
      isWanted = false
    }
  }, [search, rests])

  /** What one works with stays chosen, whatever is found meanwhile. */
  const keep = () => setPicked((held) => ({ ...held, byHand: true }))
  /** Puts a spot in the place of another, also for what is being looked for. */
  const exchange = (index: number, by: RetouchSpot, subject?: string) => {
    const old = spots[index]
    keep()
    setNotice(undefined)
    onSpots(spots.with(index, by), subject)
    setWaiting((held) =>
      held.map((each) =>
        each.replaces === old
          ? { ...each, replaces: by, copies: by.copies ?? false, patches: each.patches && by.pieces }
          : each,
      ),
    )
  }
  /** Has patches looked for, no longer for what the same spot was to become before. */
  const wait = (stroke: Waiting) => {
    setNotice(undefined)
    setWaiting((held) => [...held.filter(({ replaces }) => !replaces || replaces !== stroke.replaces), stroke])
  }
  const choose = (index: number) => {
    setNotice(undefined)
    setPicked({ index, byHand: true })
    const { radius: its, copies = false } = spots[index] ?? {}
    if (its !== undefined) setNext({ size: sizeOfRadius(its), copies })
  }
  const resize = (value: number) => {
    asked.current = value
    keep()
    setSizing(value)
    setNext((held) => ({ ...held, size: value }))
    setNotice(undefined)
  }
  const settleSize = () => {
    const wanted = asked.current
    asked.current = undefined
    setSizing(undefined)
    if (!spot || wanted === undefined || wanted === sizeOfRadius((changing ?? spot).radius)) return
    const { points = strokeOf(spot), patches = changing ? undefined : spot.pieces } = changing ?? {}
    wait({ points, radius: radiusOfSize(wanted), copies: shown.copies, replaces: spot, patches })
  }
  const moveSource = (start: RetouchSpot, by: readonly number[]) => {
    const moved = size && withPatchesMoved(start, by, size)
    if (moved && spot) exchange(chosen, moved, `retouch.${chosen}.source`)
  }
  const settleSource = () => {
    onSettle()
    setRests((count) => count + 1)
  }

  return {
    spots,
    chosen,
    waiting,
    shown,
    /** Whether its size is being chosen, under whose outline alone the photo is to be seen. */
    isSizing: sizing !== undefined,
    shows,
    notice,
    setShows,
    keep,
    choose,
    resize,
    settleSize,
    /** By a key, as one goes on tapping. */
    resizeBy: (steps: number) => {
      resize(Math.min(Math.max(shown.size + steps, SPOT_SIZES[0]), SPOT_SIZES[1]))
      settleSize()
    },
    setCopies: (copies: boolean) => {
      setNext((held) => ({ ...held, copies }))
      if (spot) exchange(chosen, tidySpot({ ...spot, copies }))
    },
    /** The next one is set as if none had been chosen. */
    leave: () => {
      setNotice(undefined)
      setPicked({ index: NOBODY, byHand: false })
    },
    /** Sets a spot where the pointer went. */
    add: (path: readonly number[][]) => {
      const news = waiting.filter(({ replaces }) => !replaces)
      // The second click of a double one.
      if (path.length === 1 && news.some(({ points, radius: its }) => offStroke(path[0], points) < its)) return
      const room = roomBeside([
        ...spots,
        ...news.map(({ points, radius: its }) => ({ radius: its, pieces: [{ points, from: [0, 0] }] })),
      ])
      if (room === 0) {
        setNotice('full')
        return
      }
      const { points } = strokeAlong(path, { radius: shown.radius, softness: 0 }, room)
      setPicked({ index: NOBODY, byHand: false })
      setNext({ size: shown.size, copies: shown.copies })
      wait({ points, radius: shown.radius, copies: shown.copies })
    },
    /** Lays the chosen spot somewhere else, where it shows something else. */
    move: (points: number[][]) => {
      if (spot) wait({ points, radius: shown.radius, copies: shown.copies, replaces: spot })
    },
    /** Has the chosen spot show what is so far from what `start`, which it was, does. */
    moveSource,
    settleSource,
    /** Moves the source of the chosen spot by a key, a step to the right and down in the frame. */
    nudge: (right: number, down: number, isLong: boolean) => {
      const middle = spot && middleOf(spot, () => true)
      if (!middle || !draft || !size) return
      const { toFrame, toPhoto } = maskMap(draft, size)
      const at = [middle.place[0] + middle.from[0], middle.place[1] + middle.from[1]]
      const { x, y } = toFrame(at)
      const step = (isLong ? LONG_STEP : STEP) * Math.max(size.width, size.height)
      const [toX, toY] = toPhoto({ x: x + right * step, y: y + down * step })
      moveSource(spot, [toX - at[0], toY - at[1]])
      settleSource()
    },
    /** `isNext` has the one after it chosen. */
    remove: (index: number, isNext = false) => {
      setNotice(undefined)
      onSpots(spots.toSpliced(index, 1))
      setWaiting((held) => held.filter(({ replaces }) => replaces !== spots[index]))
      setPicked({ index: isNext ? index : NOBODY, byHand: isNext })
    },
    /** What was said last is over, as more is done. */
    hush: () => setNotice(undefined),
    /** Takes back what was set last while patches are looked for it. Whether there was something. */
    drop: (): boolean => {
      setNotice(undefined)
      setWaiting((held) => held.slice(0, -1))
      return waiting.length > 0
    },
  }
}

export type Spots = ReturnType<typeof useSpots>

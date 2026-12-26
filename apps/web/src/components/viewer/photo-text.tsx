import { cn } from 'cn'
import {
  type ClipboardEvent,
  type CSSProperties,
  Fragment,
  memo,
  type MouseEvent,
  type PointerEvent,
  type RefObject,
  type SyntheticEvent,
  useEffect,
  useId,
  useMemo,
  useRef,
} from 'react'

import type { AssetCode, AssetTextLine } from '@/lib/api/schema.gen'
import { addressIn } from '@/lib/code-text'
import { LAYOUT_WIDTH, type PlacedLine, type PlacedWord, placeAt, placeLines } from '@/lib/photo-text'
import { MEASURED_AT, textAdvances, textWidth } from '@/lib/text-width'
import { m } from '@/paraglide/messages'

import type { ShownPhoto } from './face-tags'
import { copiedText, ownsSelection, select, selectLine, selectWord } from './text-selection'

/** As the photo eases, in `surface.tsx`. */
const EASED = 'transition-transform duration-300'
/** The size of the letters in a line, which also holds what reaches below and above them. */
const FONT_SHARE = 0.8

const stop = (event: SyntheticEvent) => event.stopPropagation()

/**
 * The text of a photo at its place on it: to select and to copy, with its links to open, or while not `readable` only
 * marks on the words that were searched for. Its QR codes are there to choose. It is laid out once and moves with the photo as one.
 */
export function PhotoText({
  lines,
  codes,
  onCode,
  shown,
  readable,
  layer,
}: {
  lines: readonly AssetTextLine[]
  codes: readonly AssetCode[]
  onCode: (code: AssetCode) => void
  shown: ShownPhoto
  readable: boolean
  /** Where the words are in the page, for a selection of them all. */
  layer: RefObject<HTMLDivElement | null>
}) {
  const { photo, eased } = shown
  // Zooming reckons the proportions anew each time, the last digits apart.
  const aspect = Math.round((photo.width / photo.height) * 1e4) / 1e4
  const placed = useMemo(() => placeLines(lines, aspect), [lines, aspect])
  // A code lies in the photo as a line does, only without words.
  const placedCodes = useMemo(
    () =>
      codes.flatMap((code) =>
        placeLines([{ corners: code.corners, words: [], goesOn: false }], aspect).map((place) => ({ code, place })),
      ),
    [codes, aspect],
  )
  const scale = photo.width / LAYOUT_WIDTH
  const style: CSSProperties & Record<'--pixel', string> = {
    width: LAYOUT_WIDTH,
    height: LAYOUT_WIDTH / aspect,
    transform: `translate(${photo.left}px, ${photo.top}px) scale(${scale})`,
    // One pixel of the screen, for outlines that stay as fine as they are at any zoom.
    '--pixel': `${1 / scale}px`,
  }
  return (
    <div
      ref={layer}
      data-photo-text={readable ? 'readable' : 'marks'}
      className={cn('absolute top-0 left-0 origin-top-left overflow-clip', eased && EASED)}
      style={style}
    >
      {readable ? (
        <>
          <Veil lines={[...placed, ...placedCodes.map(({ place }) => place)]} height={LAYOUT_WIDTH / aspect} />
          <Readable lines={placed} layer={layer} />
          {placedCodes.map(({ code, place }, index) => (
            <CodeButton key={index} code={code} place={place} onClick={() => onCode(code)} />
          ))}
        </>
      ) : (
        <div aria-hidden>
          {placed.map((line, index) => (
            <div key={index} className="absolute top-0 left-0 origin-top-left" style={flat(line)}>
              <Found words={line.words} />
            </div>
          ))}
        </div>
      )}
    </div>
  )
}

const flat = ({ width, height, matrix }: PlacedLine): CSSProperties => ({
  width,
  height,
  transform: `matrix(${matrix.join(', ')})`,
})

const Readable = memo(function Readable({
  lines,
  layer,
}: {
  lines: readonly PlacedLine[]
  layer: RefObject<HTMLDivElement | null>
}) {
  const selecting = useSelecting(lines, layer)
  if (lines.length === 0) return null
  return (
    <div
      role="group"
      aria-label={m.viewer_text()}
      className="[-webkit-touch-callout:default]"
      // The words are the browser's to select and to act on; the photo around them is the viewer's.
      onContextMenu={stop}
      onTouchStart={stop}
      onDoubleClick={stop}
      onPointerDown={selecting.onPointerDown}
      onMouseDown={selecting.onMouseDown}
      onClickCapture={selecting.onClickCapture}
      onCopy={(event: ClipboardEvent) => {
        const text = layer.current && copiedText(layer.current, lines)
        if (!text) return
        event.preventDefault()
        event.clipboardData.setData('text/plain', text)
      }}
    >
      {lines.map((line, index) => (
        <Line key={index} line={line} index={index} />
      ))}
    </div>
  )
})

/** The most letters of a code that are read out. */
const SPOKEN = 80

/** A QR code in the photo, which tells what it says. */
function CodeButton({ code, place, onClick }: { code: AssetCode; place: PlacedLine; onClick: () => void }) {
  return (
    <button
      type="button"
      data-photo-code
      data-viewer-control
      aria-label={m.viewer_code_of({ text: addressIn(code.text)?.host ?? code.text.slice(0, SPOKEN) })}
      className="pointer-events-auto absolute top-0 left-0 origin-top-left cursor-pointer rounded-[calc(var(--pixel)*6)] shadow-[0_0_0_calc(var(--pixel)*3)_var(--color-primary)] outline-none hover:bg-primary/20 focus-visible:shadow-[0_0_0_calc(var(--pixel)*4)_var(--color-ring)]"
      style={flat(place)}
      onDoubleClick={stop}
      onClick={onClick}
    />
  )
}

/** Dims the photo around the lines, which shows where there is text. */
function Veil({ lines, height }: { lines: readonly PlacedLine[]; height: number }) {
  const mask = useId()
  return (
    <svg
      aria-hidden
      viewBox={`0 0 ${LAYOUT_WIDTH} ${height}`}
      className="absolute inset-0 size-full animate-in fade-in-0"
    >
      <mask id={mask}>
        <rect width={LAYOUT_WIDTH} height={height} fill="white" />
        {lines.map((line, index) => (
          <polygon
            key={index}
            points={line.corners.map(({ x, y }) => `${x},${y}`).join(' ')}
            fill="black"
            stroke="black"
            strokeWidth={line.height * 0.3}
            strokeLinejoin="round"
          />
        ))}
      </mask>
      <rect width={LAYOUT_WIDTH} height={height} mask={`url(#${mask})`} className="fill-scrim opacity-70" />
    </svg>
  )
}

/** Marks on the words that were searched for. */
function Found({ words }: { words: readonly PlacedWord[] }) {
  return words.map(
    (word, index) =>
      word.found && (
        <span
          key={index}
          aria-hidden
          data-found
          className="absolute inset-y-0 bg-found/30 shadow-[0_0_0_calc(var(--pixel)*1.5)_var(--color-found),0_0_0_calc(var(--pixel)*2.5)_var(--color-scrim)]"
          style={{ left: word.left, width: word.width }}
        />
      ),
  )
}

function Line({ line, index }: { line: PlacedLine; index: number }) {
  const { words, links } = line
  const wordAt = (at: number, origin = 0) => {
    const word = words[at]
    if (!word) return null
    // The space takes no room, as each word is at its place, but sets them apart for screen readers.
    return (
      <Fragment key={at}>
        <Word word={word} id={`${index}-${at}`} height={line.height} left={word.left - origin} />{' '}
      </Fragment>
    )
  }
  const items = []
  for (let at = 0; at < words.length; at += 1) {
    const link = links.find(({ from }) => from === at)
    const [first, last] = link ? [words[link.from], words[link.to - 1]] : []
    if (!link || !first || !last) {
      items.push(wordAt(at))
      continue
    }
    items.push(
      <a
        key={at}
        href={link.href}
        target="_blank"
        rel="noopener noreferrer"
        draggable={false}
        className="pointer-events-auto absolute inset-y-0 rounded-[calc(var(--pixel)*3)] bg-primary/20 shadow-[0_calc(var(--pixel)*2)_0_0_var(--color-primary)] outline-none hover:bg-primary/35 focus-visible:shadow-[0_0_0_calc(var(--pixel)*3)_var(--color-ring)]"
        style={{ left: first.left, width: last.left + last.width - first.left }}
      >
        {words.slice(link.from, link.to).map((_, offset) => wordAt(link.from + offset, first.left))}
      </a>,
    )
    at = link.to - 1
  }
  return (
    <div className="absolute top-0 left-0 origin-top-left" style={flat(line)}>
      <Found words={words} />
      {items}
    </div>
  )
}

/** A word in letters nobody sees, set as wide as it is in the photo. */
function Word({ word, id, height, left }: { word: PlacedWord; id: string; height: number; left: number }) {
  const fontSize = height * FONT_SHARE
  const natural = (textWidth(word.text) * fontSize) / MEASURED_AT
  const stretch = word.width > 0 && natural > 0 ? word.width / natural : 1
  return (
    <span
      data-word={id}
      className="pointer-events-auto absolute top-0 origin-top-left cursor-text whitespace-pre text-transparent select-text selection:bg-primary/45 selection:text-transparent in-[a]:cursor-pointer"
      style={{
        left,
        height,
        fontSize,
        lineHeight: `${height}px`,
        transform: `scaleX(${stretch})`,
      }}
    >
      {word.text}
    </span>
  )
}

/**
 * Selects with the mouse from the character it goes down on to the nearest one to where it is. The browser's own way
 * loses the text as soon as the mouse is between two words, as each is an element at a place of its own. A finger
 * selects as everywhere, by holding it.
 */
function useSelecting(lines: readonly PlacedLine[], layer: RefObject<HTMLDivElement | null>) {
  const mouse = useRef(false)
  const dragged = useRef(false)
  const stopDrag = useRef<() => void>(undefined)
  useEffect(() => () => stopDrag.current?.(), [])

  // What is selected goes with a press beside it, which the photo, not being text, does not do by itself.
  useEffect(() => {
    const stage = layer.current?.closest('[data-viewer-stage]')
    if (!stage) return
    const clear = (event: Event) => {
      const onWord = event.target instanceof Element && event.target.closest('[data-word]')
      if (!onWord && layer.current && ownsSelection(layer.current)) getSelection()?.removeAllRanges()
    }
    stage.addEventListener('pointerdown', clear)
    return () => stage.removeEventListener('pointerdown', clear)
  }, [layer])

  const at = ({ clientX, clientY }: { clientX: number; clientY: number }) => {
    const rect = layer.current?.getBoundingClientRect()
    if (!rect || rect.width === 0) return undefined
    const unit = LAYOUT_WIDTH / rect.width
    return placeAt(lines, { x: (clientX - rect.left) * unit, y: (clientY - rect.top) * unit }, textAdvances)
  }

  return {
    onPointerDown: (event: PointerEvent) => {
      mouse.current = event.pointerType === 'mouse'
      // A finger on the text still swipes and zooms.
      if (mouse.current) event.stopPropagation()
    },
    onMouseDown: (event: MouseEvent) => {
      const text = layer.current
      if (!mouse.current || event.button !== 0 || !text) return
      const start = at(event)
      if (!start) return
      event.preventDefault()
      dragged.current = false
      if (event.detail === 2) return selectWord(text, start)
      if (event.detail > 2) return selectLine(text, lines, start)
      const from = (event.shiftKey && ownsSelection(text)) || start
      select(text, from, start)
      const move = (moved: globalThis.PointerEvent) => {
        const end = at(moved)
        if (!end) return
        dragged.current = true
        select(text, from, end)
      }
      const drop = () => {
        window.removeEventListener('pointermove', move)
        window.removeEventListener('pointerup', drop)
        window.removeEventListener('pointercancel', drop)
      }
      stopDrag.current = drop
      window.addEventListener('pointermove', move)
      window.addEventListener('pointerup', drop)
      window.addEventListener('pointercancel', drop)
    },
    /** The end of a selection is no click on the link under it. */
    onClickCapture: (event: MouseEvent) => {
      if (dragged.current && getSelection()?.isCollapsed === false) event.preventDefault()
      dragged.current = false
    },
  }
}

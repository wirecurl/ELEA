import { Toolbar } from '@base-ui/react/toolbar'
import { cn } from 'cn'
import { XIcon } from 'lucide-react'
import { useEffect, useId, useRef } from 'react'

import { IconButton } from '@/components/icon-button'
import { Button } from '@/components/ui/button'
import { uneditedPreviewUrl } from '@/lib/api/endpoints'
import { cutOf, letterOf } from '@/lib/persons'
import { type Draft, photoTransform, type Rect, type Size, turnedSize } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'

import { Row } from './subject-state'
import type { PersonTool } from './use-persons'

/** The size of a cut-out on the screen, upright as most people are. */
const CUT = { width: 48, height: 64 }

/** The persons of the photo in a row of cut-outs. The pointer and the focus show on the photo who each one is. */
export function PersonChoice({
  assetId,
  tool,
  draft,
  size,
  onGone,
}: {
  assetId: string
  tool: PersonTool
  draft: Draft
  size: Size
  onGone: () => void
}) {
  const { persons, pointed } = tool
  const id = useId()
  const list = useRef<HTMLDivElement>(null)
  // They were asked for, and nothing else is being done when they come. After a menu that closes in the same moment,
  // which gives the focus back to its button.
  useEffect(
    () => queueMicrotask(() => list.current?.querySelector<HTMLElement>('button:not([aria-disabled=true])')?.focus()),
    [],
  )
  const { width } = turnedSize(size, draft.quarterTurns)
  const placeOf = ({ left, width: wide }: Rect) => {
    const middle = (left + wide / 2) / width
    return middle < 1 / 3 ? m.edit_persons_left() : middle > 2 / 3 ? m.edit_persons_right() : m.edit_persons_middle()
  }
  const isFull = persons.some(({ isFree }) => !isFree)
  return (
    <Row onGone={onGone}>
      <div className="flex min-w-0 flex-1 flex-col gap-3">
        <p className="text-pretty">{tool.isBackground ? m.edit_persons_leave() : m.edit_persons_choose()}</p>
        <Toolbar.Root
          ref={list}
          aria-label={m.edit_persons_list({ count: persons.length })}
          aria-describedby={id}
          className="flex flex-wrap gap-2"
        >
          {persons.map(({ person, frame, isFree }, index) => (
            <Toolbar.Button
              key={person.map}
              disabled={!isFree}
              data-pointed={index === pointed || undefined}
              aria-label={m.edit_persons_name({ letter: letterOf(index), place: placeOf(frame) })}
              onClick={() => tool.choose(index)}
              // The first one has it from the start, which must not look as if somebody was chosen already.
              onFocus={({ currentTarget }) => currentTarget.matches(':focus-visible') && tool.point(index)}
              onBlur={() => tool.point(-1)}
              onPointerEnter={() => tool.point(index)}
              onPointerLeave={() => tool.point(-1)}
              render={
                <Button
                  variant="ghost"
                  className="relative h-auto rounded-lg p-0.5 data-pointed:bg-primary data-pointed:hover:bg-primary aria-disabled:opacity-40"
                />
              }
            >
              <CutOut assetId={assetId} frame={frame} draft={draft} size={size} />
              <PersonLetter index={index} className="absolute bottom-1 left-1" />
            </Toolbar.Button>
          ))}
        </Toolbar.Root>
        <p id={id} className="text-xs text-pretty text-muted-foreground">
          {isFull ? m.edit_persons_full() : m.edit_persons_limit()}
        </p>
      </div>
      <IconButton size="icon-sm" label={m.edit_persons_stop()} className="-my-1.5" onClick={tool.stop}>
        <XIcon />
      </IconButton>
    </Row>
  )
}

/** As on the photo and beside it. */
export function PersonLetter({ index, className }: { index: number; className?: string }) {
  return (
    <span
      aria-hidden
      className={cn(
        'flex size-5 items-center justify-center rounded-full bg-scrim text-xs font-medium text-scrim-foreground',
        className,
      )}
    >
      {letterOf(index)}
    </span>
  )
}

/** Somebody in the photo as it is turned, without its light and colour. */
function CutOut({ assetId, frame, draft, size }: { assetId: string; frame: Rect; draft: Draft; size: Size }) {
  const { left, top, width, height } = cutOf(frame, CUT)
  const scale = Math.min(CUT.width / width, CUT.height / height)
  return (
    <span className="relative block overflow-hidden rounded-md bg-viewer" style={CUT}>
      <img
        src={uneditedPreviewUrl(assetId)}
        alt=""
        draggable={false}
        className="absolute max-w-none origin-top-left"
        style={{
          left: CUT.width / 2 - (left + width / 2) * scale,
          top: CUT.height / 2 - (top + height / 2) * scale,
          width: size.width * scale,
          height: size.height * scale,
          transform: photoTransform(draft, size, scale),
        }}
      />
    </span>
  )
}

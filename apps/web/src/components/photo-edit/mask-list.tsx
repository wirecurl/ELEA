import {
  BrushIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  CircleDashedIcon,
  CloudIcon,
  type LucideIcon,
  MountainIcon,
  PlusIcon,
  SquaresIntersectIcon,
  SquaresSubtractIcon,
  SquareSplitVerticalIcon,
  SquaresUniteIcon,
  SquareUserIcon,
  UserIcon,
  UsersIcon,
  UserXIcon,
  WallpaperIcon,
} from 'lucide-react'
import { useRef, useState } from 'react'
import { flushSync } from 'react-dom'

import { IconButton } from '@/components/icon-button'
import { MENU_WIDTH } from '@/components/menu-entries'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import type { Mask } from '@/lib/api/schema.gen'
import {
  fullWords,
  JOINING_NAMES,
  kindOf,
  MASK_NAMES,
  type MaskKind,
  maskName,
  rangeWords,
  shapeNames,
  shapeNote,
  SUBJECT_MASKS,
} from '@/lib/mask-names'
import { type Joining, JOININGS, joiningOf, shapesOf } from '@/lib/masks'
import type { Draft, Size } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'

import { MaskPicture } from './mask-picture'
import type { MaskTool } from './use-masks'
import type { SoughtKind, SubjectTool } from './use-subject'

const KINDS = ['gradient', 'circle', 'brush'] as const
const SUBJECTS = ['subject', 'sky', 'person'] as const
const KIND_ICONS: Record<MaskKind, LucideIcon> = {
  gradient: SquareSplitVerticalIcon,
  circle: CircleDashedIcon,
  brush: BrushIcon,
  subject: SquareUserIcon,
  background: WallpaperIcon,
  sky: CloudIcon,
  aroundSky: MountainIcon,
  person: UserIcon,
  aroundPerson: UserXIcon,
  everyone: UsersIcon,
  aroundEveryone: WallpaperIcon,
}
const JOINING_ICONS: Record<Joining, LucideIcon> = {
  add: SquaresUniteIcon,
  subtract: SquaresSubtractIcon,
  within: SquaresIntersectIcon,
}

/** What the server finds in the photo. `off` tells those who can change it that it does not, and everyone else nothing. */
export type Offers = Partial<Record<SoughtKind, 'found' | 'off'>>

/** The models for the sky find persons, too. */
const OFF: Record<SoughtKind, () => string> = {
  subject: m.edit_subject_off,
  sky: m.edit_sky_off,
  person: m.edit_sky_off,
}

/**
 * Adds a mask, or where it `joins` them a shape of the chosen one. What that is to do comes first and then its kind, in
 * the same menu: one beside it would lie over its entries on a narrow screen.
 */
export function AddMask({
  tool,
  joins,
  subject,
  offers,
}: {
  tool: MaskTool
  joins: boolean
  subject: SubjectTool
  offers: Offers
}) {
  const [joining, setJoining] = useState<Joining>()
  const canJoin = joins && tool.mask !== undefined && tool.begins !== 'mask'
  const content = useRef<HTMLDivElement>(null)
  /** Its entries become others, and the focus goes to the one in the place of `entry`. */
  const turn = (to: Joining | undefined, entry: string) => {
    flushSync(() => setJoining(to))
    content.current?.querySelector<HTMLElement>(`[data-entry=${entry}]`)?.focus()
  }
  const full = tool.full[joining ? 'shape' : 'mask']
  const blocked = full && fullWords(full)
  const kinds = (
    <DropdownMenuGroup>
      {canJoin && !joining && <DropdownMenuLabel>{m.edit_mask_new()}</DropdownMenuLabel>}
      {KINDS.map((kind) => (
        <KindItem
          key={kind}
          kind={kind}
          blocked={blocked}
          onChoose={() => (kind === 'brush' ? tool.beginBrush(joining) : tool.add(kind, joining))}
        />
      ))}
      {SUBJECTS.flatMap((kind) => {
        const [itself, rest] = SUBJECT_MASKS[kind]
        if (offers[kind] === undefined) return []
        if (offers[kind] === 'off') return joining ? [] : <KindItem key={itself} kind={itself} blocked={OFF[kind]()} />
        const reason = subject.blocked(kind, joining !== undefined)
        if (reason) return <KindItem key={itself} kind={itself} blocked={reason} />
        // Taking away the background is keeping only the subject, and the other way round.
        return (!joining || joining === 'add' ? [itself, rest] : [itself]).map((each) => (
          <KindItem
            key={each}
            kind={each}
            blocked={blocked}
            onChoose={() => subject.add({ kind, isBackground: each === rest, joining })}
          />
        ))
      })}
    </DropdownMenuGroup>
  )
  return (
    <DropdownMenu onOpenChange={(open) => open && setJoining(undefined)}>
      <DropdownMenuTrigger render={<IconButton label={m.edit_mask_add()} />}>
        <PlusIcon />
      </DropdownMenuTrigger>
      <DropdownMenuContent ref={content} align="end" className={MENU_WIDTH}>
        {joining && (
          <>
            <DropdownMenuItem
              closeOnClick={false}
              aria-label={m.edit_shape_back({ joining: JOINING_NAMES[joining]() })}
              onClick={() => turn(undefined, joining)}
            >
              <ChevronLeftIcon />
              {JOINING_NAMES[joining]()}
            </DropdownMenuItem>
            <DropdownMenuSeparator />
          </>
        )}
        {kinds}
        {canJoin && !joining && (
          <DropdownMenuGroup>
            <DropdownMenuSeparator />
            <DropdownMenuLabel>{m.edit_mask_this()}</DropdownMenuLabel>
            {JOININGS.map((each) => {
              const Icon = JOINING_ICONS[each]
              return (
                <DropdownMenuItem
                  key={each}
                  data-entry={each}
                  closeOnClick={false}
                  onClick={() => turn(each, KINDS[0])}
                >
                  <Icon />
                  {JOINING_NAMES[each]()}
                  <ChevronRightIcon className="ml-auto" />
                </DropdownMenuItem>
              )
            })}
          </DropdownMenuGroup>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

/** What to add, and what is in the way of that. */
function KindItem({ kind, blocked, onChoose }: { kind: MaskKind; blocked?: string; onChoose?: () => void }) {
  const Icon = KIND_ICONS[kind]
  return (
    <DropdownMenuItem data-entry={kind} disabled={blocked !== undefined} onClick={onChoose}>
      <Icon />
      <span className="flex min-w-0 flex-col">
        {MASK_NAMES[kind]()}
        {blocked && <span className="text-xs font-normal text-pretty">{blocked}</span>}
      </span>
    </DropdownMenuItem>
  )
}

/** The masks of a photo, under the chosen one its shapes where there are several. */
export function MaskList({
  assetId,
  tool,
  draft,
  size,
}: {
  assetId: string
  tool: MaskTool
  draft: Draft
  size: Size
}) {
  const shown = tool.drawn ? tool.masks.toSpliced(tool.chosen, 1, tool.drawn) : tool.masks
  return (
    <ul aria-label={m.edit_masks()} className="flex flex-col">
      {shown.map((mask, index) => {
        const isChosen = index === tool.chosen
        return (
          <li key={index} className="rounded-xl has-[>[aria-current]]:bg-muted">
            <Button
              variant="ghost"
              aria-current={isChosen || undefined}
              onClick={() => tool.choose(index)}
              className="h-auto w-full justify-start gap-3 rounded-xl p-2 text-left"
            >
              <MaskPicture assetId={assetId} mask={isChosen ? (tool.mask ?? mask) : mask} draft={draft} size={size} />
              <span className="flex min-w-0 flex-col">
                <span className="truncate text-sm font-medium">{maskName(shown, index)}</span>
                {mask.brightness && <Note>{rangeWords(mask.brightness)}</Note>}
              </span>
            </Button>
            {isChosen && shapesOf([mask]).length > 1 && <ShapeList tool={tool} mask={mask} />}
          </li>
        )
      })}
    </ul>
  )
}

function ShapeList({ tool, mask }: { tool: MaskTool; mask: Mask }) {
  const names = shapeNames(mask)
  return (
    <ul aria-label={m.edit_shapes()} className="flex flex-col gap-0.5 px-1 pb-1">
      {shapesOf([mask]).map((shape, index) => {
        const Icon = index === 0 ? KIND_ICONS[kindOf(shape)] : JOINING_ICONS[joiningOf(shape)]
        const note = shapeNote(shape)
        return (
          <li key={index}>
            <Button
              variant="ghost"
              aria-current={index === tool.index || undefined}
              onClick={() => tool.choose(tool.chosen, index)}
              className="h-auto min-h-9 w-full justify-start gap-3 rounded-lg py-1 pr-2 pl-4 text-left aria-[current]:bg-background"
            >
              <Icon className="text-muted-foreground" />
              <span className="flex min-w-0 flex-col">
                <span className="truncate text-sm font-normal">{names[index]}</span>
                {note && <Note>{note}</Note>}
              </span>
            </Button>
          </li>
        )
      })}
    </ul>
  )
}

const Note = ({ children }: { children: string }) => (
  <span className="truncate text-xs font-normal text-muted-foreground">{children}</span>
)

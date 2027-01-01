import { BrushIcon, ContrastIcon, CopyIcon, EraserIcon, EyeIcon, PipetteIcon, Trash2Icon } from 'lucide-react'

import { EntryMenu } from '@/components/entry-menus'
import { IconButton } from '@/components/icon-button'
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import type { EntryGroups } from '@/lib/entries'
import { fullWords, JOINING_NAMES, maskAmountName, maskName, shapeNames } from '@/lib/mask-names'
import { hasShape, joinedAs, JOININGS, joiningOf, MASK_AMOUNTS } from '@/lib/masks'
import type { Draft, Size } from '@/lib/photo-edit'
import { type Brush, BRUSH_SIZES, NEW_BRUSH } from '@/lib/stroke'
import { m } from '@/paraglide/messages'

import { AmountSlider } from './amount-slider'
import { BrightnessSlider } from './brightness-slider'
import { EDITOR_KEYS } from './editor-shortcuts'
import { AddMask, MaskList, type Offers } from './mask-list'
import { PersonChoice } from './person-choice'
import { EXPOSURE_RANGE, TRACKS } from './slider-ranges'
import { SubjectState } from './subject-state'
import { TintControls } from './tint-controls'
import type { MaskTool } from './use-masks'
import type { PersonTool } from './use-persons'
import type { Picker } from './use-picker'
import type { SubjectTool } from './use-subject'

/** The masks of a photo, and what the chosen one of them changes. */
export function MaskControls({
  assetId,
  draft,
  size,
  tool,
  tint,
  joins,
  subject,
  persons,
  offers,
  onSettle,
  onGone,
}: {
  assetId: string
  draft: Draft | undefined
  size: Size | undefined
  tool: MaskTool
  /** Picks the colour a mask is left in, where the server knows that. */
  tint: Pick<Picker, 'isOn' | 'toggle'> | undefined
  /** Whether the server knows masks of several shapes, and all but a range. */
  joins: boolean
  /** Finds the subject of the photo, its sky and its persons, where the server does. */
  subject: SubjectTool
  /** Those of whom one is to be chosen. */
  persons: PersonTool | undefined
  offers: Offers
  onSettle: () => void
  /** Hears when what has the focus goes. */
  onGone: () => void
}) {
  const { mask, shape, brush } = tool
  const isEmpty = tool.masks.length === 0 && !tool.begins
  const name = mask && maskName(tool.masks.toSpliced(tool.chosen, 1, mask), tool.chosen)
  /** Of what has to be seen while it changes. */
  const settle = () => {
    tool.setMoving(false)
    onSettle()
  }

  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center justify-between">
        <h3 className="text-sm font-medium">{m.edit_masks()}</h3>
        <AddMask tool={tool} joins={joins} subject={subject} offers={offers} />
      </div>
      <SubjectState tool={subject} onGone={onGone} />
      {persons && draft && size && (
        <PersonChoice assetId={assetId} tool={persons} draft={draft} size={size} onGone={onGone} />
      )}
      {isEmpty && (
        <Empty className="p-6">
          <EmptyHeader>
            <EmptyTitle>{m.edit_masks_empty()}</EmptyTitle>
            <EmptyDescription>{m.edit_masks_about()}</EmptyDescription>
          </EmptyHeader>
        </Empty>
      )}
      {draft && size && !isEmpty && <MaskList assetId={assetId} tool={tool} draft={draft} size={size} />}
      {tool.begins === 'mask' && (
        <section aria-label={name} className="flex flex-col gap-2 pt-1">
          <p className="text-sm text-muted-foreground">{m.edit_brush_about()}</p>
          <BrushControls brush={brush} onBrush={tool.setBrush} />
        </section>
      )}
      {mask && shape && tool.begins !== 'mask' && (
        <section aria-label={name} className="flex flex-col gap-2">
          <div className="flex items-center gap-1 pt-1">
            <h3 className="line-clamp-2 min-w-0 flex-1 text-sm font-medium text-balance">{name}</h3>
            <IconButton
              label={m.edit_mask_area()}
              aria-pressed={tool.showsArea}
              className="aria-pressed:bg-muted"
              onClick={() => tool.setShowsArea(!tool.showsArea)}
            >
              <EyeIcon />
            </IconButton>
            {hasShape(shape) && (
              <IconButton
                label={m.edit_brush()}
                shortcut={EDITOR_KEYS.brush}
                aria-pressed={tool.paints}
                className="aria-pressed:bg-muted"
                onClick={() => tool.setPaints(!tool.paints)}
              >
                <BrushIcon />
              </IconButton>
            )}
            <IconButton
              label={m.edit_mask_invert()}
              // The name of all but a subject says it already.
              aria-pressed={mask.inverted === true && !mask.subject}
              className="aria-pressed:bg-muted"
              onClick={tool.invert}
            >
              <ContrastIcon />
            </IconButton>
            <EntryMenu label={m.menu_more()} groups={moreOf(tool)} />
          </div>
          {tool.paints && (
            <BrushControls brush={brush} onBrush={tool.setBrush} erasable={!tool.begins} full={tool.room < 1} />
          )}
          <BrightnessSlider
            range={mask.brightness}
            canInvert={joins}
            labelEnd={
              tint && (
                <IconButton
                  size="icon-sm"
                  label={m.edit_mask_tint_pick()}
                  aria-pressed={tint.isOn}
                  className="text-muted-foreground aria-pressed:bg-muted aria-pressed:text-foreground"
                  onClick={tint.toggle}
                  onDoubleClick={(event) => event.stopPropagation()}
                >
                  <PipetteIcon />
                </IconButton>
              )
            }
            onChange={(brightness) => {
              tool.setMoving(true)
              tool.change({ brightness }, 'brightness')
            }}
            onSettle={settle}
          />
          {mask.color && (
            <TintControls
              range={mask.color}
              canInvert={joins}
              onChange={(color) => {
                tool.setMoving(true)
                tool.change({ color }, 'color')
              }}
              onSettle={settle}
            />
          )}
          {shape.circle && (
            <AmountSlider
              label={m.edit_mask_feather()}
              value={shape.circle.feather}
              neutral={50}
              min={0}
              disabled={false}
              onChange={(feather) => {
                tool.setMoving(true)
                tool.setShape({ ...shape, circle: shape.circle && { ...shape.circle, feather } }, 'feather')
              }}
              onSettle={settle}
            />
          )}
          {MASK_AMOUNTS.map((name) => (
            <AmountSlider
              key={name}
              label={maskAmountName(name)}
              value={mask.adjustments?.[name] ?? 0}
              {...(name === 'exposure' && EXPOSURE_RANGE)}
              {...((name === 'temperature' || name === 'tint') && { track: TRACKS[name] })}
              disabled={false}
              onChange={(value) => {
                // Under the red of the area no change could be seen.
                tool.setShowsArea(false)
                tool.change({ adjustments: { ...mask.adjustments, [name]: value } }, name)
              }}
              onSettle={onSettle}
            />
          ))}
        </section>
      )}
    </div>
  )
}

/** What else can be done with the chosen shape of a mask that has several, and with the mask. */
function moreOf(tool: MaskTool): EntryGroups {
  const { drawn, shape, index } = tool
  const names = drawn ? shapeNames(drawn) : []
  const removes = { shortcut: EDITOR_KEYS.removeMask, icon: Trash2Icon, destructive: true }
  const ofShape: EntryGroups =
    !shape || names.length < 2 || tool.begins
      ? []
      : [
          {
            title: names[index],
            entries:
              index === 0
                ? []
                : JOININGS.map((joining) => ({
                    key: joining,
                    label: JOINING_NAMES[joining](),
                    chosen: joiningOf(shape) === joining,
                    choose: () => tool.setShape(joinedAs(shape, joining)),
                  })),
          },
          [
            {
              key: 'invert-shape',
              label: m.edit_shape_invert(),
              icon: ContrastIcon,
              run: () => tool.setShape({ ...shape, inverted: !shape.inverted }),
            },
            ...(index === 0
              ? []
              : [{ ...removes, key: 'delete-shape', label: m.edit_shape_delete(), run: tool.removeShape }]),
          ],
        ]
  return [
    ...ofShape,
    [
      {
        key: 'duplicate',
        label: m.edit_mask_duplicate(),
        icon: CopyIcon,
        blocked: tool.canDuplicate ? undefined : fullWords(tool.full.mask ?? 'shapes'),
        run: tool.duplicate,
      },
    ],
    [
      {
        ...removes,
        key: 'delete',
        label: m.edit_mask_delete(),
        shortcut: index === 0 ? removes.shortcut : undefined,
        run: tool.removeMask,
      },
    ],
  ]
}

/** How the brush paints. */
function BrushControls({
  brush,
  onBrush,
  erasable = false,
  full = false,
}: {
  brush: Brush
  onBrush: (brush: Brush) => void
  /** Whether there is something to erase. */
  erasable?: boolean
  /** Whether no further stroke fits. */
  full?: boolean
}) {
  return (
    <div role="group" aria-label={m.edit_brush()} className="flex flex-col gap-2 border-y py-3">
      {erasable && (
        <ToggleGroup
          aria-label={m.edit_brush_switch()}
          variant="outline"
          size="sm"
          spacing={0}
          value={[brush.erases ? 'erase' : 'paint']}
          onValueChange={([value]) => value && onBrush({ ...brush, erases: value === 'erase' })}
          className="self-center"
        >
          <ToggleGroupItem value="paint">
            <BrushIcon data-icon="inline-start" />
            {m.edit_brush_paint()}
          </ToggleGroupItem>
          <ToggleGroupItem value="erase">
            <EraserIcon data-icon="inline-start" />
            {m.edit_brush_erase()}
          </ToggleGroupItem>
        </ToggleGroup>
      )}
      <AmountSlider
        label={m.edit_brush_size()}
        value={brush.size}
        neutral={NEW_BRUSH.size}
        min={BRUSH_SIZES[0]}
        max={BRUSH_SIZES[1]}
        disabled={false}
        onChange={(size) => onBrush({ ...brush, size })}
        onSettle={() => {}}
      />
      <AmountSlider
        label={m.edit_mask_feather()}
        value={brush.softness}
        neutral={NEW_BRUSH.softness}
        min={0}
        disabled={false}
        onChange={(softness) => onBrush({ ...brush, softness })}
        onSettle={() => {}}
      />
      {full && (
        <p role="alert" className="text-sm text-muted-foreground">
          {m.edit_brush_full()}
        </p>
      )}
    </div>
  )
}

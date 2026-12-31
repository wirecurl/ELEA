import { Radio } from '@base-ui/react/radio'
import { useQuery } from '@tanstack/react-query'
import { cn } from 'cn'
import { WandSparklesIcon } from 'lucide-react'
import { type ReactNode, useEffect, useEffectEvent, useRef, useState } from 'react'
import { toast } from 'sonner'

import { LoadError } from '@/components/load-error'
import { ActionButton } from '@/components/selection/action-button'
import { RadioGroup } from '@/components/ui/radio-group'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { styled } from '@/lib/adjustments'
import { presetsQuery } from '@/lib/api/endpoints'
import { laid } from '@/lib/base'
import type { Adjustments, EditStyle, PhotoEdit, Preset } from '@/lib/api/schema.gen'
import { laidExactlyOn, laidOn, ownOf, styleIn } from '@/lib/edit-style'
import { UNEDITED } from '@/lib/photo-edit'
import { agreed } from '@/lib/process'
import {
  autoStyle,
  builtInStyles,
  choiceOf,
  findStyle,
  groupsOf,
  notesOf,
  presetsIn,
  type Style,
  styleOf,
} from '@/lib/presets'
import { m } from '@/paraglide/messages'

import { ChosenStyle } from './chosen-style'
import { EditPreview } from './edit-preview'
import { type FittingProblem, useFittedStyles } from './use-fitted-styles'
import type { PreviewSource } from './use-preview-source'

const BUILT_IN = 'builtIn'
const UNGROUPED = 'ungrouped'
const GROUP = 'group:'
const NONE = 'none'

const collectionOf = ({ group }: Preset) => (typeof group === 'string' ? GROUP + group : UNGROUPED)

function stylesOf(collection: string, presets: readonly Preset[]): Style[] {
  if (collection === BUILT_IN) return builtInStyles()
  return presetsIn(presets, collection === UNGROUPED ? undefined : collection.slice(GROUP.length)).map(styleOf)
}

const PROBLEMS: Record<FittingProblem, () => string> = {
  offline: m.edit_looks_offline,
  notReady: m.edit_looks_not_ready,
  failed: m.edit_looks_not_fitted,
}

const LAYOUTS = {
  /** A strip where there is little room, with a place below it for what is chosen, so that the photo above stays put. */
  panel: {
    grid: 'flex flex-col gap-3 p-1 max-lg:min-h-57 lg:grid lg:grid-cols-3 lg:gap-x-2.5',
    tiles:
      'gap-2.5 max-lg:-m-1 max-lg:auto-cols-[5rem] max-lg:grid-flow-col max-lg:overflow-x-auto max-lg:p-1 max-lg:pb-3 lg:contents',
    chosen: 'lg:order-(--after-3) lg:col-span-full',
  },
  dialog: {
    grid: 'grid grid-cols-3 gap-x-2.5 gap-y-3 p-1 sm:grid-cols-5',
    tiles: 'contents',
    chosen: 'order-(--after-3) col-span-full sm:order-(--after-5)',
  },
} as const

/** The place of the last tile in the row of the one at `index`. What has the same place but comes later follows it. */
const endOfRow = (index: number, columns: number) => (Math.floor(index / columns) + 1) * columns - 1

/**
 * The correction, the built-in looks and the user's presets, each as a preview of the very photo with it, and how
 * strong the chosen one is. `onChange` gets what is then laid on the photo in the place of what was.
 */
export function LookPicker({
  assetId,
  source,
  edit,
  style: kept,
  withNone = true,
  forMany = false,
  disabled,
  layout,
  action,
  onChange,
  onSettle,
}: {
  assetId: string
  source: PreviewSource | undefined
  /** How the photo is shown, with the light and colour the style is in. */
  edit: PhotoEdit | undefined
  style: EditStyle | undefined
  /** Whether to offer to go without. */
  withNone?: boolean
  /** Whether the photo only stands for others, each of which will be fitted on its own. */
  forMany?: boolean
  disabled: boolean
  layout: keyof typeof LAYOUTS
  /** What else there is to do, at the end of the line of the collection. */
  action?: ReactNode
  /** With `subject` it is one change with those before it of the same subject. */
  onChange: (style: EditStyle | undefined, subject?: string) => void
  onSettle: () => void
}) {
  const query = useQuery(presetsQuery)
  const presets = query.data ?? []
  const [opened, setOpened] = useState<string>()
  // Chosen, but not fitted yet.
  const [awaited, setAwaited] = useState<string>()
  const auto = autoStyle()
  const adjustments = edit?.adjustments ?? {}
  const style = styleIn(adjustments, kept)
  const own = ownOf(adjustments, style)
  const chosen = style && findStyle([auto, ...builtInStyles(), ...presets.map(styleOf)], style)

  const collections = [
    { value: BUILT_IN, label: m.edit_looks_built_in() },
    ...groupsOf(presets).map((group) => ({ value: GROUP + group, label: group })),
    ...(presetsIn(presets, undefined).length > 0 ? [{ value: UNGROUPED, label: m.edit_looks_ungrouped() }] : []),
  ]
  const wanted = opened ?? (chosen?.preset ? collectionOf(chosen.preset) : BUILT_IN)
  const collection = collections.some(({ value }) => value === wanted) ? wanted : BUILT_IN
  const styles = [auto, ...stylesOf(collection, presets)]
  const fitting = useFittedStyles(assetId, edit && { ...edit, adjustments: own }, styles)
  const { problem } = fitting

  const layFitted = (next: Style): EditStyle | undefined => {
    const found = fitting.isCurrent ? fitting.of(next) : undefined
    return found && laidOn(own, choiceOf(next, false), found)
  }
  /** All of a style on the photo, or nothing while it is being fitted. */
  const lay = (next: Style): EditStyle | undefined => {
    const fitted = layFitted(next)
    if (fitted || !problem) return fitted
    if (forMany) return laidOn(own, choiceOf(next, false), styled(laid(edit?.raw, next.settings), own))
    // The correction is nothing but fitted.
    return next.id === auto.id ? undefined : laidExactlyOn(own, choiceOf(next, true), edit?.raw)
  }
  const pick = (id: string) => {
    const next = styles.find((offered) => offered.id === id)
    const chooses = next && lay(next)
    setAwaited(next && !chooses ? id : undefined)
    if (chooses || !next) onChange(chooses)
  }
  const expected = styles.find(({ id }) => id === awaited)
  const hasArrived = expected !== undefined && lay(expected) !== undefined
  const finish = useEffectEvent(() => expected && pick(expected.id))
  useEffect(() => {
    // What is awaited ends with its arrival, which nobody here causes.
    // oxlint-disable-next-line react/set-state-in-effect
    if (hasArrived) finish()
  }, [hasArrived])

  const again = chosen && lay(chosen)
  const isFitted = !style?.exact
  // The correction is nothing but fitted, and what is gone could not be fitted again.
  const canChange = chosen !== undefined && chosen.id !== auto.id && (isFitted || (again !== undefined && !again.exact))
  /** Exchanges the chosen style for the same one laid on exactly or fitted, as strong as it was. */
  const changeFit = () => {
    if (!style) return
    const next = isFitted ? laidExactlyOn(own, style, edit?.raw) : again
    if (!next) return
    onChange({ ...next, strength: style.strength })
    const unfitted = forMany ? m.edit_look_unfitted_each() : m.edit_look_unfitted()
    const refitted = forMany ? m.edit_look_fitted_each() : m.edit_look_fitted()
    toast(isFitted ? unfitted : refitted, { id: 'look-fit', duration: 2500 })
  }

  const tiles = [...(withNone ? [undefined] : []), ...styles]
  const shownOf = (offered: Style | undefined) => {
    if (!offered) return own
    if (style && offered.id === chosen?.id) return style.fitted ?? {}
    const found = fitting.of(offered)
    if (found || !problem) return found
    return agreed({ ...edit, adjustments: styled(laid(edit?.raw, offered.settings), own) }, own.process).adjustments
  }
  const place = tiles.findIndex((offered) => offered !== undefined && offered.id === chosen?.id)
  const strip = useRef<HTMLDivElement>(null)
  useEffect(() => {
    strip.current?.querySelector('[data-checked]')?.scrollIntoView({ block: 'nearest', inline: 'center' })
  }, [collection])
  // Below a look at the bottom its strength would be out of sight.
  const strength = useRef<HTMLDivElement>(null)
  useEffect(() => {
    strength.current?.scrollIntoView({ block: 'nearest' })
  }, [chosen?.id])
  const { grid, tiles: tilesLayout, chosen: chosenLayout } = LAYOUTS[layout]

  return (
    <div className="flex min-w-0 flex-col gap-3">
      <div className="flex items-center gap-1">
        {collections.length > 1 ? (
          <Select items={collections} value={collection} onValueChange={(next) => next !== null && setOpened(next)}>
            <SelectTrigger aria-label={m.edit_looks_collection()} className="mr-1 min-w-0 flex-1">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {collections.map(({ value, label }) => (
                <SelectItem key={value} value={value}>
                  {label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        ) : (
          <p className="min-w-0 flex-1 truncate pl-1 text-sm font-medium">{m.edit_looks_built_in()}</p>
        )}
        <ActionButton
          label={forMany ? m.edit_look_fit_each() : m.edit_look_fit()}
          icon={WandSparklesIcon}
          pressed={isFitted}
          inactive={disabled || !canChange}
          className="aria-pressed:text-primary"
          onClick={changeFit}
        />
        {action}
      </div>
      {query.isError && <LoadError error={query.error} onRetry={() => void query.refetch()} />}
      <div role="status" className="text-xs text-pretty text-muted-foreground empty:hidden">
        {problem && (forMany ? m.style_preview_exact() : PROBLEMS[problem]())}
      </div>
      <div className={grid}>
        <RadioGroup
          ref={strip}
          aria-label={m.edit_looks()}
          value={awaited ?? (style ? (chosen?.id ?? null) : withNone ? NONE : null)}
          onValueChange={(next) => typeof next === 'string' && pick(next)}
          disabled={disabled}
          className={tilesLayout}
        >
          {tiles.map((offered, index) => (
            <Tile
              key={offered?.id ?? NONE}
              value={offered?.id ?? NONE}
              name={offered?.name ?? m.edit_look_none()}
              order={index}
              source={source}
              edit={edit}
              adjustments={shownOf(offered)}
              waiting={offered !== undefined && offered.id === awaited}
              disabled={offered?.id === auto.id && problem !== undefined && lay(auto) === undefined}
            />
          ))}
        </RadioGroup>
        {style && (
          <ChosenStyle
            ref={strength}
            style={style}
            notes={notesOf(chosen?.preset?.notes ?? [])}
            disabled={disabled}
            onStrength={(strength) => onChange({ ...style, strength }, 'strength')}
            onSettle={onSettle}
            order={{ '--after-3': endOfRow(place, 3), '--after-5': endOfRow(place, 5) }}
            className={cn('flex flex-col gap-2 rounded-xl bg-muted/60 p-3 pt-2', chosenLayout)}
          />
        )}
      </div>
      {query.isSuccess && presets.length === 0 && (
        <p className="text-xs text-pretty text-muted-foreground">{m.edit_looks_import_hint()}</p>
      )}
    </div>
  )
}

/** A look over the photo. Without `adjustments` it is not known yet what they become with it. */
function Tile({
  value,
  name,
  order,
  source,
  edit,
  adjustments,
  waiting,
  disabled,
}: {
  value: string
  name: string
  order: number
  source: PreviewSource | undefined
  /** The crop and rotation. */
  edit: PhotoEdit | undefined
  adjustments: Adjustments | undefined
  /** Whether it was chosen and is laid on as soon as it can be. */
  waiting: boolean
  disabled: boolean
}) {
  const picture = cn(
    'aspect-square w-full rounded-lg ring-offset-2 ring-offset-background',
    'group-focus-visible:ring-3 group-focus-visible:ring-ring/60 group-data-checked:ring-2 group-data-checked:ring-primary',
  )
  return (
    <Radio.Root
      value={value}
      disabled={disabled}
      style={{ order }}
      className="group flex min-w-0 cursor-pointer flex-col gap-1.5 outline-none data-disabled:cursor-default data-disabled:opacity-50"
    >
      <span className="relative">
        {adjustments ? (
          <EditPreview source={source} edit={{ ...(edit ?? UNEDITED), adjustments }} className={picture} />
        ) : (
          <Skeleton className={picture} />
        )}
        {waiting && (
          <span className="absolute inset-0 flex items-center justify-center rounded-lg bg-background/50">
            <Spinner aria-label={m.edit_look_fitting({ name })} />
          </span>
        )}
      </span>
      <span
        title={name}
        className="w-full truncate text-center text-xs text-muted-foreground group-data-checked:font-medium group-data-checked:text-foreground"
      >
        {name}
      </span>
    </Radio.Root>
  )
}

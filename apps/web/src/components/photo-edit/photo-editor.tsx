import { useQuery } from '@tanstack/react-query'
import {
  BandageIcon,
  BookmarkPlusIcon,
  CircleDashedIcon,
  CropIcon,
  HistoryIcon,
  InfoIcon,
  PaletteIcon,
  Redo2Icon,
  SquareSplitHorizontalIcon,
  SparklesIcon,
  SunIcon,
  SwatchBookIcon,
  Undo2Icon,
  XIcon,
} from 'lucide-react'
import { type KeyboardEvent, type SyntheticEvent, useEffect, useEffectEvent, useMemo, useRef, useState } from 'react'
import { toast } from 'sonner'

import { ActionAlert } from '@/components/action-alert'
import { EDITOR_BAR, EditorDialog, EditorHistory, EditorTitle, type InEditorDialog } from '@/components/editor-dialog'
import { EntryMenu } from '@/components/entry-menus'
import { IconButton } from '@/components/icon-button'
import { LoadError } from '@/components/load-error'
import { ActionButton } from '@/components/selection/action-button'
import { ASSET_KEYS } from '@/components/selection/asset-keys'
import { AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { ShortcutsDialog } from '@/components/shortcuts'
import { Spinner } from '@/components/ui/spinner'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { PictureNote } from '@/components/viewer/picture-note'
import { shownResource, uneditedFile } from '@/components/viewer/resource'
import { useMediaQuery } from '@/hooks/use-media-query'
import { tidy } from '@/lib/adjustments'
import { assetQuery, serverInfoQuery } from '@/lib/api/endpoints'
import type { Adjustments, BrushStroke, EditStyle, Mask, VersionNames } from '@/lib/api/schema.gen'
import { findMap, smallPicture } from '@/lib/color/painter'
import { rangeOf, whiteOf } from '@/lib/color/pick'
import { useCopiedColour } from '@/lib/copied-colour'
import { ownOf, resultOf, withOwnChange } from '@/lib/edit-style'
import {
  begin,
  canRedo,
  canUndo,
  changed,
  current,
  redone,
  saved,
  type Session,
  settled,
  undone,
  wentTo,
} from '@/lib/edit-steps'
import { hasShape } from '@/lib/masks'
import {
  type Draft,
  draftOf,
  type EditState,
  isKnown,
  isPlain,
  levelled,
  mirror,
  photoSize,
  pixelsOf,
  sameState,
  settingsOf,
  type Size,
  stateOf,
  turn,
  turnedSize,
  UNEDITED,
} from '@/lib/photo-edit'
import { NO_SPOTS } from '@/lib/retouch/spots'
import { RANGE_NAMES } from '@/lib/setting-names'
import { asksForShortcuts, isForText, isShortcut, shortcutLabel } from '@/lib/shortcuts'
import { BRUSH_SIZES, NEW_BRUSH, roomIn } from '@/lib/stroke'
import { versionOf, VERSIONS_SINCE } from '@/lib/versions'
import { m } from '@/paraglide/messages'

import { ColourControls } from './colour-controls'
import { CropControls } from './crop-controls'
import { ARROWS } from './crop-frame'
import { DetailControls } from './detail-controls'
import { EditHistory } from './edit-history'
import { type CanvasKeys, EditorCanvas } from './editor-canvas'
import { EDITOR_KEYS, editorShortcuts } from './editor-shortcuts'
import { Histogram } from './histogram'
import { LightControls } from './light-controls'
import { LookControls } from './look-controls'
import { MaskControls } from './mask-controls'
import { SpotControls } from './spot-controls'
import { useAim } from './use-aim'
import { useCopyColour } from './use-copy-colour'
import { PEEK_KEY, usePeek } from './use-peek'
import { useDetailed } from './use-detailed'
import { useLut } from './use-lut'
import { useMagnifier } from './use-magnifier'
import { usePhotoEdits } from './use-photo-edits'
import { LeapsContext } from './use-let-go'
import { usePicker } from './use-picker'
import { useLevel } from './use-level'
import { usePreviewSource } from './use-preview-source'
import { useSpots } from './use-spots'
import { useWidePreview } from './use-wide-preview'
import { useWithSpots } from './use-with-spots'
import { SaveVersionDialog } from './version-dialog'

/** How many pixels of the photo the histogram counts. */
const COUNTED_PIXELS = 20_000

const PARTS = [
  { value: 'crop', label: m.edit_crop, icon: CropIcon },
  { value: 'looks', label: m.edit_looks, icon: SwatchBookIcon },
  { value: 'light', label: m.edit_light, icon: SunIcon },
  { value: 'colour', label: m.edit_colour, icon: PaletteIcon },
  { value: 'detail', label: m.edit_detail, icon: SparklesIcon },
  { value: 'masks', label: m.edit_masks, icon: CircleDashedIcon },
  { value: 'retouch', label: m.edit_retouch, icon: BandageIcon },
] as const
type Part = (typeof PARTS)[number]['value']

/** What comparing shows where it is not the photo without its light and colour. */
const COMPARED: Partial<Record<Part, { action: () => string; note: () => string }>> = {
  crop: { action: m.edit_compare, note: m.viewer_original },
  retouch: { action: m.edit_compare_retouch, note: m.edit_without_retouch },
}

/** Crops a photo and changes its light, colour and detail on the whole screen. The file stays as it is. */
export function PhotoEditor({
  assetId,
  open,
  history,
  onOpenChange,
}: {
  assetId: string
  open: boolean
  /** Whether it opens with the history of the photo. */
  history: boolean
  onOpenChange: (open: boolean) => void
}) {
  const [leaps, setLeaps] = useState(0)
  return (
    <EditorDialog open={open} onOpenChange={onOpenChange}>
      {(dialog) => (
        <LeapsContext value={leaps}>
          <Editor assetId={assetId} history={history} onLeap={() => setLeaps((count) => count + 1)} {...dialog} />
        </LeapsContext>
      )}
    </EditorDialog>
  )
}

/** The preview of the photo's file, once it is loaded. */
interface Preview extends Size {
  image: HTMLImageElement
}

function Editor({
  assetId,
  history,
  onLeap,
  onUnsaved,
  onCancel,
  onSaved,
  ref,
}: {
  assetId: string
  history: boolean
  /** The photo becomes something else than what a drag that goes on makes of it. */
  onLeap: () => void
} & InEditorDialog) {
  const asset = useQuery(assetQuery(assetId))
  const server = useQuery(serverInfoQuery)
  const canvas = useRef<CanvasKeys>(null)
  const [preview, setPreview] = useState<Preview | 'failed'>()
  const [session, setSession] = useState<Session>()
  const [part, setPart] = useState<Part>('crop')
  const [compares, setComparing] = useState(false)
  const [picked, setPicked] = useState(0)
  // Which mask the first stroke of a brush is to begin; before that it would be a mask of nothing.
  const [begun, setBegun] = useState<number>()
  const [heldBrush, setBrush] = useState(NEW_BRUSH)
  // A mask without a shape has nothing else to do with the pointer.
  const [paints, setPaints] = useState<boolean>()
  // Where the mask is shows when asked for, and for as long as that is being changed.
  const [showsArea, setShowsArea] = useState(false)
  const [moving, setMoving] = useState(false)
  // Whether it is to be saved once all patches are found, and as which version.
  const [waits, setWaits] = useState<{ keep?: VersionNames }>()
  const [names, setNames] = useState(false)
  const [helpOpen, setHelpOpen] = useState(false)
  const [showsHistory, setShowsHistory] = useState(history)
  const tabs = useRef<HTMLDivElement>(null)
  // On a very narrow screen not all of them have room.
  useEffect(() => {
    tabs.current?.querySelector('[data-active]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  }, [part])
  const wide = useMediaQuery('(min-width: 1280px)')
  const edits = usePhotoEdits()
  const copied = useCopiedColour()
  const copyColour = useCopyColour()

  const known = isKnown(asset.data?.edit?.settings ?? UNEDITED)
  const ready = known && asset.data && preview && preview !== 'failed' ? { asset: asset.data, preview } : undefined
  const size = ready && photoSize(shownResource(ready.asset), ready.preview)
  const before: EditState = { edit: asset.data?.edit?.settings ?? UNEDITED, style: asset.data?.edit?.style }
  const now = session ?? (size && begin(draftOf(before.edit, size, before.style)))
  const draft = now && current(now).draft
  const settings = draft && size && settingsOf(draft, size)
  const cut = settings && size && pixelsOf(settings.crop, turnedSize(size, settings.quarterTurns))
  const adjustments = settings?.adjustments ?? NEUTRAL
  const colours = { adjustments, masks: settings?.masks }
  const image = ready?.preview.image
  const comparing = compares && ready !== undefined
  // Where they are set it is only the spots that are left out.
  const isSpotless = comparing && part === 'retouch'
  const seen = isSpotless && draft ? { ...draft, retouch: NO_SPOTS } : draft
  // What is drawn from: the preview that is shown, or the same in more colours.
  const ground = useWidePreview(assetId, ready && shownResource(ready.asset)?.id) ?? image
  const healed = useWithSpots(ground, seen?.retouch ?? NO_SPOTS)
  const isReduced = image !== undefined && size !== undefined && image.naturalWidth < size.width
  const made = useLut(colours, useDetailed(healed, adjustments, size?.width, isReduced))
  const lut = made?.lut
  const photo = made?.picture ?? ground
  const picture = useMemo(() => photo && smallPicture(photo, COUNTED_PIXELS), [photo])
  const source = usePreviewSource(image, size)
  const disabled = !draft
  const peek = usePeek(comparing, setComparing)
  const magnifier = useMagnifier()

  const update = (next: Session) => {
    if (!size || edits.pending) return
    setSession(next)
    // What is changed has to be seen.
    setComparing(false)
    onUnsaved(!sameState(stateOf(current(next).draft, size), before))
  }
  const change = (make: (draft: Draft, size: Size) => Draft, subject?: string) => {
    if (!now || !draft || !size) return
    const next = make(draft, size)
    if (sameState(stateOf(next, size), stateOf(draft, size))) {
      // The ratio and the like are no part of the photo yet.
      if (next !== draft) setSession({ ...now, steps: now.steps.with(now.at, { ...current(now), draft: next }) })
      return
    }
    update(changed(now, { draft: next, subject }, Date.now()))
  }
  const letGo = () => {
    onLeap()
    // Nothing else tells so when a mask goes with the pointer or a key still down.
    setMoving(false)
  }
  /** Changes it whatever is being dragged. */
  const replace = (make: Parameters<typeof change>[0]) => {
    letGo()
    change(make)
  }
  const settle = () => setSession((held) => held && settled(held, Date.now()))
  const adjust = (next: Adjustments, subject: string) =>
    change(
      ({ style, ...held }) => ({
        ...held,
        adjustments: next,
        style: style && withOwnChange(style, held.adjustments, next),
      }),
      subject,
    )
  const lay = (style: EditStyle | undefined, subject?: string) =>
    change(
      (held) => ({ ...held, adjustments: style ? resultOf(style) : ownOf(held.adjustments, held.style), style }),
      subject,
    )
  const setMasks = (masks: readonly Mask[], subject?: string) => change((held) => ({ ...held, masks }), subject)
  const white = usePicker({
    id: 'white',
    photo: healed,
    find: whiteOf,
    onFound: (found) => {
      adjust(tidy({ ...adjustments, ...found }), 'white')
      settle()
    },
  })
  const aim = useAim({ photo: healed, adjustments, onAdjust: adjust, onSettle: settle })
  const stopPicking = () => {
    white.stop()
    tint.stop()
    aim.stop()
  }
  const show = (next: Part) => {
    stopPicking()
    setPart(next)
  }
  const level = useLevel(image, draft, (found) => {
    const next = found && draft && size && levelled(draft, size, found)
    const tell = (text: string) => toast.info(text, { id: 'level' })
    if (!next) tell(m.edit_automatic_unclear())
    else if (sameState(stateOf(next, size), stateOf(draft, size))) tell(m.edit_automatic_level())
    else replace(() => next)
  })
  const spots = useSpots({
    image,
    size,
    draft,
    onSpots: (retouch, subject) => change((held) => ({ ...held, retouch }), subject),
    onSettle: settle,
  })
  const isSearching = spots.waiting.length > 0
  /** What is only being looked for goes first. */
  const undo = () => {
    letGo()
    if (!spots.drop() && now) update(undone(now))
  }
  const redo = () => {
    letGo()
    spots.hush()
    if (now) update(redone(now))
  }

  const masks = draft?.masks ?? []
  const begins = begun === masks.length
  // The last one when the one that was picked is gone.
  const chosen = begins ? begun : Math.min(picked, masks.length - 1)
  const chosenMask: Mask | undefined = begins ? {} : chosen < 0 ? undefined : masks[chosen]
  // There is nothing to erase yet.
  const brush = begins ? { ...heldBrush, erases: false } : heldBrush
  const painting = chosenMask !== undefined && (paints ?? !hasShape(chosenMask))
  const tint = usePicker({
    id: 'tint',
    photo: healed,
    find: rangeOf,
    onFound: (color) => {
      if (!chosenMask) return
      setMasks(masks.with(chosen, { ...chosenMask, color: { ...color, inverted: chosenMask.color?.inverted } }))
      setShowsArea(true)
    },
  })
  const choose = (index: number) => {
    tint.stop()
    setPicked(index)
    setBegun(undefined)
    setPaints(undefined)
  }
  const beginBrush = () => {
    if (!draft) return
    choose(masks.length)
    setBegun(masks.length)
    setShowsArea(true)
  }
  const addStroke = (stroke: BrushStroke) => {
    if (begins) {
      setMasks([...masks, { strokes: [stroke] }])
      setBrush(brush)
    } else if (chosenMask)
      setMasks(masks.with(chosen, { ...chosenMask, strokes: [...(chosenMask.strokes ?? []), stroke] }))
  }
  const resizeBrush = (steps: number) =>
    setBrush((held) => ({ ...held, size: Math.min(Math.max(held.size + steps, BRUSH_SIZES[0]), BRUSH_SIZES[1]) }))
  const removeMask = () => {
    letGo()
    setMasks(masks.toSpliced(chosen, 1))
    choose(Math.max(chosen - 1, 0))
    // Its handles and buttons may go with it, and the shortcuts with the focus on them.
    ref.current?.focus()
  }

  const removeSpot = () => {
    letGo()
    spots.remove(spots.chosen)
    // Its button goes with it.
    ref.current?.focus()
  }

  const copy = () => settings && copyColour(assetId, adjustments, draft.style)
  const paste = () => {
    if (copied) replace((held) => ({ ...held, ...copied }))
    else
      toast.info(m.action_colour_paste(), {
        description: m.colour_paste_none({ key: shortcutLabel(ASSET_KEYS.copyColour) }),
      })
  }

  /** Says whether it was done. A name alone is worth saving, too. */
  const store = async (keep?: VersionNames): Promise<boolean> => {
    if (!now || !size || !settings || edits.pending) return false
    // Saved again, an edit that could not be drawn is tried once more.
    const same = sameState({ edit: settings, style: draft.style }, before) && asset.data?.edit?.state !== 'failed'
    const { steps, ...state } = saved(now, size)
    const isDone = (same && !keep) || (await edits.set(assetId, state, steps, keep))
    if (isDone) onSaved()
    return isDone
  }
  // Closed at once, it could not say that there is nothing for the last spot.
  const storeNow = useEffectEvent(async () => spots.notice !== 'none' && spots.notice !== 'full' && store(waits?.keep))
  useEffect(() => {
    if (waits && !isSearching) void storeNow().then((isDone) => !isDone && setWaits(undefined))
  }, [waits, isSearching])
  // What was set last belongs to it.
  const save = (keep?: VersionNames) => (isSearching ? setWaits({ keep }) : void store(keep))

  /** Not from a dialog over the editor. */
  const isOwn = ({ target, currentTarget }: SyntheticEvent<HTMLElement>) =>
    target instanceof Node && currentTarget.contains(target)
  const onKeyDownCapture = (event: KeyboardEvent<HTMLElement>) => {
    if (!isOwn(event)) return
    // Not the whole editor.
    if ((white.isOn || aim.isOn || tint.isOn) && event.key === 'Escape') stopPicking()
    else if (!canvas.current?.onHoldKey(event)) return
    event.preventDefault()
    event.stopPropagation()
  }
  /** Says whether it took the key. */
  const onMaskKey = (event: KeyboardEvent) => {
    if (isShortcut(event, EDITOR_KEYS.removeMask) && chosen >= 0 && !begins) removeMask()
    else if (isShortcut(event, EDITOR_KEYS.brush) && chosenMask && hasShape(chosenMask)) setPaints(!painting)
    else if (isShortcut(event, EDITOR_KEYS.brush) && !chosenMask) beginBrush()
    else if (!painting) return false
    else if (isShortcut(event, EDITOR_KEYS.erase) && !begins) setBrush((held) => ({ ...held, erases: !held.erases }))
    else if (isShortcut(event, EDITOR_KEYS.smaller)) resizeBrush(-SIZE_STEP)
    else if (isShortcut(event, EDITOR_KEYS.larger)) resizeBrush(SIZE_STEP)
    else return false
    return true
  }
  /** Says whether it took the key. */
  const onSpotKey = (event: KeyboardEvent) => {
    // Everywhere else an arrow key has its own use.
    const arrow = event.target === ref.current ? ARROWS.get(event.key) : undefined
    if (isShortcut(event, EDITOR_KEYS.removeSpot) && spots.chosen >= 0) removeSpot()
    else if (isShortcut(event, EDITOR_KEYS.smaller)) spots.resizeBy(-SIZE_STEP)
    else if (isShortcut(event, EDITOR_KEYS.larger)) spots.resizeBy(SIZE_STEP)
    else if (arrow && !event.altKey && !event.ctrlKey && !event.metaKey) spots.nudge(...arrow, event.shiftKey)
    else return false
    return true
  }
  const onPartKey = (event: KeyboardEvent) =>
    part === 'masks' ? onMaskKey(event) : part === 'retouch' && onSpotKey(event)
  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (!isOwn(event)) return
    if (event.target instanceof HTMLInputElement && event.target.type !== 'range') return
    if (event.defaultPrevented || peek.onKey(event) || canvas.current?.onKey(event)) return
    if (isShortcut(event, EDITOR_KEYS.undo)) undo()
    else if (isShortcut(event, EDITOR_KEYS.redo)) redo()
    else if (isShortcut(event, ASSET_KEYS.copyColour) && !isForText(event)) copy()
    else if (isShortcut(event, ASSET_KEYS.pasteColour) && !isForText(event)) paste()
    else if (asksForShortcuts(event)) setHelpOpen(true)
    else if (isShortcut(event, EDITOR_KEYS.turnRight)) replace((held) => turn(held, 1))
    else if (isShortcut(event, EDITOR_KEYS.turnLeft)) replace((held) => turn(held, 3))
    else if (isShortcut(event, EDITOR_KEYS.mirror)) replace(mirror)
    else if (isShortcut(event, EDITOR_KEYS.level)) level()
    else if (isShortcut(event, EDITOR_KEYS.white)) {
      if (part !== 'colour') show('colour')
      aim.stop()
      if (draft) white.toggle()
    } else if (isShortcut(event, EDITOR_KEYS.history)) setShowsHistory((shown) => !shown)
    else if (!onPartKey(event)) return
    event.preventDefault()
  }

  const versions = asset.data?.versions ?? []
  const hasVersions = (server.data?.editing ?? 0) >= VERSIONS_SINCE
  const edit: EditState | undefined = settings && { edit: settings, style: draft.style }
  const named = edit && sameState(edit, before) ? versionOf(versions, edit)?.name : undefined
  const isOriginal = size !== undefined && draft !== undefined && sameState(stateOf(draft, size), { edit: UNEDITED })
  const pickingNote = white.isOn
    ? m.edit_white_about()
    : tint.isOn
      ? m.edit_mask_tint_about()
      : aim.isOn &&
        (!aim.aimed
          ? m.edit_aim_about()
          : aim.aimed.map((name) => RANGE_NAMES[name]()).join(', ') || m.edit_aim_colourless())
  const counted = picture && (
    <Histogram picture={picture} lut={lut === 'failed' ? undefined : lut} vignette={adjustments.vignette} />
  )
  const states = now && source && (
    <EditHistory
      assetId={assetId}
      source={source}
      session={now}
      kept={hasVersions ? versions : undefined}
      onStep={(index) => {
        letGo()
        spots.hush()
        update(wentTo(now, index))
        if (!wide) setShowsHistory(false)
      }}
      onEdit={({ edit, style }) => {
        spots.hush()
        replace((_, whole) => draftOf(edit, whole, style))
        if (!wide) setShowsHistory(false)
      }}
    />
  )

  return (
    <div
      ref={ref}
      tabIndex={-1}
      className="flex min-h-0 flex-1 flex-col outline-none"
      onFocus={(event) => canvas.current?.onFocus(event)}
      onKeyDownCapture={onKeyDownCapture}
      onKeyDown={onKeyDown}
    >
      <header className={EDITOR_BAR}>
        <IconButton size="icon-lg" label={m.ui_cancel()} onClick={onCancel}>
          <XIcon />
        </IconButton>
        <EditorTitle>{m.edit_title()}</EditorTitle>
        <ActionButton
          label={m.edit_undo()}
          shortcut={EDITOR_KEYS.undo}
          icon={Undo2Icon}
          inactive={!now || !(isSearching || canUndo(now))}
          onClick={undo}
        />
        <ActionButton
          label={m.edit_redo()}
          shortcut={EDITOR_KEYS.redo}
          icon={Redo2Icon}
          inactive={!now || !canRedo(now)}
          onClick={redo}
        />
        <Compare label={COMPARED[part]?.action() ?? m.edit_compare_colour()} button={peek.button} disabled={!ready} />
        <EntryMenu
          label={m.menu_more()}
          groups={[
            [
              {
                key: 'history',
                label: showsHistory ? m.edit_history_hide() : m.edit_history_show(),
                icon: HistoryIcon,
                shortcut: EDITOR_KEYS.history,
                run: () => setShowsHistory((shown) => !shown),
              },
            ],
            hasVersions
              ? [
                  {
                    key: 'save-version',
                    label: m.version_save(),
                    icon: BookmarkPlusIcon,
                    blocked: isOriginal
                      ? m.edit_is_original()
                      : named === undefined
                        ? undefined
                        : m.version_kept_already({ name: named }),
                    run: () => setNames(edit !== undefined && !waits && !edits.pending),
                  },
                ]
              : [],
            [
              {
                key: 'reset',
                label: m.info_edit_reset(),
                icon: Undo2Icon,
                blocked: isOriginal ? m.edit_is_original() : undefined,
                run: () => replace((_, whole) => draftOf(UNEDITED, whole)),
              },
            ],
          ]}
        />
        <ShortcutsDialog
          open={helpOpen}
          onOpenChange={setHelpOpen}
          sections={[editorShortcuts()]}
          note={m.edit_zoom_mouse()}
        />
        {edit && (
          <SaveVersionDialog
            open={names}
            state={edit}
            before={before}
            versions={versions}
            onOpenChange={setNames}
            onSave={(name, earlier) => save({ name, earlier })}
          />
        )}
        <Button
          className="ml-auto max-[16rem]:px-2"
          onClick={() => save()}
          disabled={!settings || waits !== undefined || edits.pending}
        >
          {(waits !== undefined || edits.pending) && <Spinner data-icon="inline-start" />}
          {m.ui_save()}
        </Button>
      </header>
      {asset.isError || !known || preview === 'failed' ? (
        <div className="flex flex-1 items-center justify-center p-4">
          {asset.isError ? (
            <LoadError error={asset.error} onRetry={() => void asset.refetch()} />
          ) : !known ? (
            <ActionAlert
              action={
                <Button variant="outline" size="sm" onClick={() => window.location.reload()}>
                  {m.edit_unknown_reload()}
                </Button>
              }
            >
              <InfoIcon />
              <AlertDescription>{m.edit_unknown()}</AlertDescription>
            </ActionAlert>
          ) : (
            <p className="max-w-md text-center text-muted-foreground">{m.viewer_preview_unavailable()}</p>
          )}
        </div>
      ) : (
        <div className="flex min-h-0 flex-1 flex-col lg:flex-row">
          <EditorHistory wide={wide} open={showsHistory} onOpenChange={setShowsHistory}>
            {states}
          </EditorHistory>
          <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
            <div className="pointer-events-none absolute inset-x-0 top-3 z-10 flex justify-center px-3">
              <PictureNote>{comparing ? (COMPARED[part]?.note() ?? m.edit_without_colour()) : pickingNote}</PictureNote>
            </div>
            <EditorCanvas
              ref={canvas}
              assetId={assetId}
              file={asset.data && uneditedFile(asset.data)}
              draft={seen}
              size={size}
              cropping={part === 'crop'}
              comparing={comparing && !isSpotless}
              photo={photo}
              healed={healed}
              ground={ground}
              // The browser scales the bare photo with other edges, which must not show as a look fades to nothing.
              lut={lut === 'failed' || (isPlain(colours) && !draft?.style) ? undefined : lut}
              mask={
                part === 'masks' && chosenMask
                  ? {
                      mask: chosenMask,
                      // Its red would hide the colours to choose from.
                      showsArea: (showsArea || moving) && !tint.isOn,
                      painting: painting ? { brush, room: roomIn(masks, chosenMask), onStroke: addStroke } : undefined,
                      onChange: (mask) => setMasks(masks.with(chosen, mask), `masks.${chosen}.shape`),
                      onMoving: setMoving,
                    }
                  : undefined
              }
              spots={part === 'retouch' && !comparing ? spots : undefined}
              image={image}
              onPick={white.isOn ? white.pick : tint.isOn ? tint.pick : undefined}
              aim={aim.isOn ? aim : undefined}
              magnifier={part === 'detail' && !comparing ? magnifier : undefined}
              caption={
                <p role="status" className="min-h-5 text-center text-xs text-muted-foreground tabular-nums">
                  {lut === 'failed'
                    ? m.edit_look_missing()
                    : cut && m.info_pixels({ width: cut.width, height: cut.height })}
                </p>
              }
              onLoad={(loaded) =>
                setPreview({ width: loaded.naturalWidth, height: loaded.naturalHeight, image: loaded })
              }
              onError={() => setPreview('failed')}
              onChange={(next) => change(() => next, 'crop')}
              onSettle={settle}
            />
          </div>
          <Tabs
            value={part}
            onValueChange={(next) => {
              show(PARTS.find(({ value }) => value === next)?.value ?? 'crop')
              // It takes a moment, which the first slider would have to wait for.
              if (next === 'detail' && photo) void findMap(photo, 'detail')
            }}
            className="min-h-0 shrink-0 gap-0 border-t max-lg:max-h-[50svh] lg:w-88 lg:border-t-0 lg:border-l"
          >
            {/* Below the parts on phones: above them it would move with their height. */}
            <div className="flex shrink-0 justify-center p-2 max-[21rem]:px-0.5 max-lg:order-last max-lg:pb-[max(--spacing(3),env(safe-area-inset-bottom))] lg:pt-4">
              <TabsList
                ref={tabs}
                aria-label={m.edit_parts()}
                className="max-w-full scroll-p-1 overflow-x-auto [scrollbar-width:none] group-data-horizontal/tabs:h-11"
              >
                {PARTS.map(({ value, label, icon: Icon }) => (
                  <Tooltip key={value}>
                    <TooltipTrigger render={<TabsTrigger value={value} aria-label={label()} className="min-w-11" />}>
                      <Icon />
                    </TooltipTrigger>
                    <TooltipContent>{label()}</TooltipContent>
                  </Tooltip>
                ))}
              </TabsList>
            </div>
            <TabsContent value="crop" className={PANEL}>
              <CropControls draft={draft} size={size} onChange={change} onLevel={level} onSettle={settle} />
            </TabsContent>
            <TabsContent value="light" className={PANEL}>
              {counted}
              <LightControls adjustments={adjustments} disabled={disabled} onAdjust={adjust} onSettle={settle} />
            </TabsContent>
            <TabsContent value="colour" className={PANEL}>
              {counted}
              <ColourControls
                adjustments={adjustments}
                disabled={disabled}
                white={{
                  isOn: white.isOn,
                  toggle: () => {
                    aim.stop()
                    white.toggle()
                  },
                }}
                aim={{
                  ...aim,
                  toggle: () => {
                    white.stop()
                    aim.toggle()
                  },
                }}
                onAdjust={adjust}
                onSettle={settle}
              />
            </TabsContent>
            <TabsContent value="detail" className={PANEL}>
              {counted}
              <DetailControls
                adjustments={adjustments}
                disabled={disabled}
                hasSharpness={(server.data?.editing ?? 0) >= SHARPENING}
                magnifier={magnifier}
                onAdjust={adjust}
                onSettle={settle}
              />
            </TabsContent>
            <TabsContent value="masks" className={PANEL}>
              <MaskControls
                draft={draft}
                size={size}
                chosen={chosen}
                showsArea={showsArea}
                painting={painting}
                brush={brush}
                tint={(server.data?.editing ?? 0) >= MASK_COLOURS ? tint : undefined}
                onPainting={setPaints}
                onBrush={setBrush}
                onBeginBrush={beginBrush}
                onChoose={choose}
                onShowArea={setShowsArea}
                onMasks={setMasks}
                onRemove={removeMask}
                onMoving={setMoving}
                onSettle={settle}
              />
            </TabsContent>
            <TabsContent value="retouch" className={PANEL}>
              <SpotControls tool={spots} disabled={disabled} onRemove={removeSpot} />
            </TabsContent>
            <TabsContent value="looks" className={PANEL}>
              <LookControls
                assetId={assetId}
                source={source}
                edit={settings}
                style={draft?.style}
                disabled={disabled}
                onChange={lay}
                onSettle={settle}
              />
            </TabsContent>
          </Tabs>
        </div>
      )}
    </div>
  )
}

const NEUTRAL: Adjustments = {}
/** From which `editing` of its server on a photo can be sharpened and lose noise. */
const SHARPENING = 6
/** From which on a mask can be left in one colour only. */
const MASK_COLOURS = 8
/** How much a key makes the brush larger. */
const SIZE_STEP = 5
// The part that is left goes at once, or both would share the height for a moment and the new one scroll.
const PANEL =
  'flex min-h-0 data-ending-style:hidden flex-col gap-3 overflow-y-auto p-3 lg:p-4 lg:pb-[max(--spacing(4),env(safe-area-inset-bottom))]'

/** Switches to the photo without its edit, or shows it for as long as it is held. */
function Compare({
  label,
  button,
  disabled,
}: {
  label: string
  button: ReturnType<typeof usePeek>['button']
  disabled: boolean
}) {
  return (
    <IconButton
      label={label}
      hint={m.peek_hint({ label, key: PEEK_KEY })}
      disabled={disabled}
      className="touch-none aria-pressed:bg-muted"
      {...button}
    >
      <SquareSplitHorizontalIcon />
    </IconButton>
  )
}

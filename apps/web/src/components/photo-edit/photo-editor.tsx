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
import { assetQuery, meQuery, serverInfoQuery } from '@/lib/api/endpoints'
import type { Adjustments, EditStyle, Mask, MaskSubject, VersionNames } from '@/lib/api/schema.gen'
import { baseAfter, carried, mostActing, settledBase, slider } from '@/lib/base'
import { findMap, smallPicture } from '@/lib/color/painter'
import { rangeOf, whiteOf } from '@/lib/color/pick'
import { useCopiedColour } from '@/lib/copied-colour'
import { somebodyName } from '@/lib/improvement-words'
import { type Improved, improvementIn, withImprovement } from '@/lib/improvements'
import { ownOf, resultOf, withOwnChange } from '@/lib/edit-style'
import {
  baseOf,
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
import { hasShape, subjectOfKind } from '@/lib/masks'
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
import { agreed, exposedBy, newestProcess, processOf } from '@/lib/process'
import { onPicture, withLight, withoutLight } from '@/lib/relight/light-steps'
import { EYES_SINCE, NO_EYES } from '@/lib/retouch/eyes'
import { NO_SPOTS } from '@/lib/retouch/spots'
import { RANGE_NAMES } from '@/lib/setting-names'
import { asksForShortcuts, isForText, isShortcut, shortcutLabel } from '@/lib/shortcuts'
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
import { ImprovementChips, SkyHint } from './improvement-chips'
import { ImprovementControls } from './improvement-controls'
import { LightControls } from './light-controls'
import { LookControls } from './look-controls'
import { MaskControls } from './mask-controls'
import type { Offers } from './mask-list'
import { RetouchControls } from './retouch-controls'
import { SomebodyChoice } from './somebody-choice'
import { useAim } from './use-aim'
import { useCopyColour } from './use-copy-colour'
import { PEEK_KEY, usePeek } from './use-peek'
import { useDetailed } from './use-detailed'
import { useEyes } from './use-eyes'
import { useLut } from './use-lut'
import { type MaskTool, useMasks } from './use-masks'
import { useMagnifier } from './use-magnifier'
import { usePersons } from './use-persons'
import { usePhotoEdits } from './use-photo-edits'
import { LeapsContext } from './use-let-go'
import { usePicker } from './use-picker'
import { useLevel } from './use-level'
import { usePreviewSource } from './use-preview-source'
import { useSensorLight } from './use-sensor-light'
import { useSky } from './use-sky'
import { useSomebody } from './use-somebody'
import { useSpots } from './use-spots'
import { type SoughtKind, useSubject } from './use-subject'
import { useWidePreview } from './use-wide-preview'
import { useWithRetouch } from './use-with-retouch'
import { SaveVersionDialog } from './version-dialog'

/** How many pixels of the photo the histogram counts. */
const COUNTED_PIXELS = 20_000

const PARTS = [
  { value: 'looks', label: m.edit_looks, icon: SwatchBookIcon },
  { value: 'crop', label: m.edit_crop, icon: CropIcon },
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
  const [part, setPart] = useState<Part>('looks')
  const [asked, setImproved] = useState<'photo' | Improved>('photo')
  // Whether a tap is for a red eye instead of a spot.
  const [isOnEyes, setIsOnEyes] = useState(false)
  const [compares, setComparing] = useState(false)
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

  const isReadable = isKnown(asset.data?.edit?.settings ?? UNEDITED)
  const ready = isReadable && asset.data && preview && preview !== 'failed' ? { asset: asset.data, preview } : undefined
  const size = ready && photoSize(shownResource(ready.asset), ready.preview)
  const found = useSensorLight(ready?.asset, ready && shownResource(ready.asset)?.id, (light) =>
    setSession((held) => held && (light === 'refused' ? withoutLight(held) : withLight(held))),
  )
  const light = found === 'refused' ? undefined : found
  const known = asset.data?.edit
  const kept: EditState = { edit: known?.settings ?? UNEDITED, style: known?.style }
  const before = found === 'refused' ? onPicture(kept) : kept
  const now = session ?? (size && begin(draftOf(before.edit, size, before.style)))
  const draft = now && current(now).draft
  const settings = draft && size && settingsOf(draft, size)
  const cut = settings && size && pixelsOf(settings.crop, turnedSize(size, settings.quarterTurns))
  const adjustments = settings?.adjustments ?? NEUTRAL
  // From what a change that asks for other light starts.
  const raw = draft && baseAfter(draft, light !== undefined)
  const colours = { adjustments, masks: settings?.masks, raw: settings?.raw }
  const image = ready?.preview.image
  const comparing = compares && ready !== undefined
  // Where they are set it is only the spots and eyes that are left out.
  const isBare = comparing && part === 'retouch'
  const seen = isBare && draft ? { ...draft, retouch: NO_SPOTS, eyes: NO_EYES } : draft
  // What is drawn from: the preview that is shown, or the same in more colours.
  const ground = useWidePreview(assetId, ready && shownResource(ready.asset)?.id) ?? image
  const healed = useWithRetouch(
    ground,
    seen?.retouch ?? NO_SPOTS,
    seen?.eyes ?? NO_EYES,
    colours.raw ? light : undefined,
  )
  const isReduced = image !== undefined && size !== undefined && image.naturalWidth < size.width
  const { made, retry } = useLut(assetId, colours, useDetailed(healed, adjustments, size?.width, isReduced), light)
  const lut = made?.lut
  const photo = made?.picture ?? ground
  const picture = useMemo(() => photo && smallPicture(photo, COUNTED_PIXELS), [photo])
  const source = usePreviewSource(assetId, image, size, light)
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
  /**
   * `make` gets the draft, which starts from the light if it did not ask for any other before, and last how an exposure
   * changes light where it had none.
   */
  const change = (make: (draft: Draft, size: Size, process: number | undefined) => Draft, subject?: string) => {
    if (!now || !draft || !size) return
    const at = Date.now()
    // On its way a slider passes 0, where nothing tells any more what the exposure was.
    const base = baseOf(now, subject, at)
    const process = processOf(base, newestProcess(server.data?.editing ?? 0))
    const held = { ...draft, raw: baseAfter(base, light !== undefined) }
    const next = settledBase(agreed(make(held, size, process), process))
    if (sameState(stateOf(next, size), stateOf(draft, size))) {
      // The ratio and the like are no part of the photo yet.
      if (next !== draft) setSession({ ...now, steps: now.steps.with(now.at, { ...current(now), draft: next }) })
      return
    }
    update(changed(now, { draft: next, subject }, at))
  }
  const letGo = () => {
    onLeap()
    // Nothing else tells so when a mask goes with the pointer or a key still down.
    tool.setMoving(false)
  }
  /** Changes it whatever is being dragged. */
  const replace = (make: Parameters<typeof change>[0]) => {
    letGo()
    change(make)
  }
  const settle = () => setSession((held) => held && settled(held, Date.now()))
  const adjust = (next: Adjustments, subject: string) =>
    change(({ style, ...held }, _, process) => {
      const exposed = exposedBy(next, process)
      return { ...held, adjustments: exposed, style: style && withOwnChange(style, held.adjustments, exposed) }
    }, subject)
  /** The style is one for an edit that starts from what this one shows. */
  const lay = (style: EditStyle | undefined, subject?: string) =>
    change(
      (held) => ({ ...held, raw, adjustments: style ? resultOf(style) : ownOf(held.adjustments, held.style), style }),
      subject,
    )
  /** Goes to a state as it was saved. */
  const restore = (state: EditState) => {
    letGo()
    if (!now || !draft || !size) return
    const { edit, style } = found === 'refused' ? onPicture(state) : state
    const next = draftOf(edit, size, style)
    if (sameState(stateOf(next, size), stateOf(draft, size))) return
    update(changed(now, { draft: next, isRestored: true }, Date.now()))
  }
  const tool = useMasks({
    draft,
    size,
    onMasks: (masks, subject) => change((held) => ({ ...held, masks }), subject),
    onChoose: () => tint.stop(),
  })
  const white = usePicker({
    id: 'white',
    photo: healed,
    find: (pixels, space) => whiteOf(pixels, space, mostActing(raw)),
    onFound: ({ temperature, tint: redder }) => {
      adjust(tidy({ ...adjustments, temperature: Math.round(slider(raw, temperature)), tint: redder }), 'white')
      settle()
    },
  })
  const aim = useAim({ photo: healed, adjustments, raw: settings?.raw, onAdjust: adjust, onSettle: settle })
  const stopPicking = () => {
    white.stop()
    tint.stop()
    aim.stop()
  }
  const show = (next: Part) => {
    stopPicking()
    if (next !== 'masks') subject.dropPersons()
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
  const file = asset.data && uneditedFile(asset.data)
  const eyes = useEyes({
    ground,
    file,
    size,
    draft,
    onEyes: (next) => change((held) => ({ ...held, eyes: next })),
    onSettle: settle,
  })
  const { subjects = false, sky = false, persons: findsPersons = false, editing = 0 } = server.data ?? {}
  const hasSkies = editing >= MASK_SKY
  const searched = { assetId, version: ready && shownResource(ready.asset)?.id, source, masks: tool.masks }
  const skyTool = useSky({ ...searched, isOn: hasSkies && sky })
  const somebody = useSomebody({
    ...searched,
    raw,
    isOn: editing >= MASK_PERSONS && findsPersons,
    findsSubjects: subjects,
    hasEveryone: editing >= MASK_EVERYONE,
    isHeld: hasSkies && sky && skyTool.sought.state === 'searching',
  })
  const subject = useSubject(assetId, tool, skyTool.subject)
  const persons = usePersons(assetId, subject, draft, size)
  const isAdmin = useQuery(meQuery).data?.isAdmin ?? false
  const offerOf = (kind: SoughtKind, isFound: boolean, tells: boolean) =>
    isFound || (kind !== 'person' && subjectOfKind(tool.masks, kind)) ? 'found' : tells ? 'off' : undefined
  const offers: Offers = {
    subject: editing >= MASK_SUBJECTS ? offerOf('subject', subjects, isAdmin) : undefined,
    // One switch turns on both, so what is said of the subject is enough while that is off.
    sky: editing >= MASK_SKY ? offerOf('sky', sky, isAdmin && subjects) : undefined,
    person: editing >= MASK_PERSONS ? offerOf('person', findsPersons, isAdmin && subjects) : undefined,
  }
  const improves = { photo: true, sky: hasSkies && skyTool.isOffered, subject: somebody.isOffered }
  const improved = improves[asked] ? asked : 'photo'
  const putMasks = (next: readonly Mask[], subject?: string) =>
    change((held) => ({ ...held, raw, masks: next }), subject)
  const improvement = {
    source,
    edit: settings && { ...settings, raw },
    process: draft && processOf(draft, newestProcess(editing)),
    disabled,
    onChange: putMasks,
    onSettle: settle,
    onAdjust: (mask: number) => {
      tool.choose(mask)
      show('masks')
      ref.current?.focus()
    },
    onGone: () => ref.current?.focus(),
  }
  /** What was made of one of them goes over to another one. */
  const improveOther = (subject: MaskSubject) => {
    somebody.choose(subject)
    const laid = improvementIn(tool.masks, 'subject', raw)
    const next = laid && withImprovement(tool.masks, laid, subject, raw)
    if (typeof next === 'object') putMasks(next)
  }
  const hush = () => {
    spots.hush()
    eyes.hush()
    subject.hush()
  }
  // A mask that has yet to come changes nothing, a shape of one that is there may. Of which person nobody said yet.
  const isShapeSearched = subject.search?.joining !== undefined && subject.search.kind !== 'person'
  const isSearching = spots.waiting.length > 0 || eyes.waiting.length > 0 || isShapeSearched
  /** What is only being looked for goes first. */
  const undo = () => {
    letGo()
    const [first, second] = isOnEyes ? [eyes, spots] : [spots, eyes]
    if (!subject.drop() && !first.drop() && !second.drop() && now) update(undone(now))
  }
  const redo = () => {
    letGo()
    hush()
    if (now) update(redone(now))
  }

  const tint = usePicker({
    id: 'tint',
    photo: healed,
    find: rangeOf,
    onFound: (color) => {
      if (!tool.mask) return
      tool.change({ color: { ...color, inverted: tool.mask.color?.inverted } })
      tool.setShowsArea(true)
    },
  })
  const masks: MaskTool = {
    ...tool,
    removeMask: () => removed(tool.removeMask),
    removeShape: () => removed(tool.removeShape),
  }
  function removed(remove: () => void) {
    letGo()
    remove()
    // Its handles and buttons may go with it, and the shortcuts with the focus on them.
    ref.current?.focus()
  }

  const removeChosen = () => {
    letGo()
    if (isOnEyes) eyes.remove(eyes.chosen)
    else spots.remove(spots.chosen)
    // Its button goes with it.
    ref.current?.focus()
  }

  const copy = () => settings && copyColour(assetId, settings, draft.style)
  const paste = () => {
    if (copied) replace((held) => ({ ...held, ...carried(copied, held.raw) }))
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
  // Closed at once, it could not say that there is nothing for the last spot or eye.
  const isMissed = [spots.notice, eyes.notice].some((notice) => notice === 'none' || notice === 'full')
  const storeNow = useEffectEvent(async () => !isMissed && store(waits?.keep))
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
    if (persons && event.key === 'Escape') persons.stop()
    else if ((white.isOn || aim.isOn || tint.isOn) && event.key === 'Escape') stopPicking()
    else if (!canvas.current?.onHoldKey(event)) return
    event.preventDefault()
    event.stopPropagation()
  }
  /** Says whether it took the key. */
  const onMaskKey = (event: KeyboardEvent) => {
    if (isShortcut(event, EDITOR_KEYS.removeMask) && masks.chosen >= 0 && !masks.begins) masks.removeShape()
    else if (isShortcut(event, EDITOR_KEYS.brush) && masks.shape && hasShape(masks.shape))
      masks.setPaints(!masks.paints)
    else if (isShortcut(event, EDITOR_KEYS.brush) && !masks.mask) masks.beginBrush()
    else if (!masks.paints) return false
    else if (isShortcut(event, EDITOR_KEYS.erase) && !masks.begins)
      masks.setBrush({ ...masks.brush, erases: !masks.brush.erases })
    else if (isShortcut(event, EDITOR_KEYS.smaller)) masks.resizeBrush(-SIZE_STEP)
    else if (isShortcut(event, EDITOR_KEYS.larger)) masks.resizeBrush(SIZE_STEP)
    else return false
    return true
  }
  /** Says whether it took the key. */
  const onRetouchKey = (event: KeyboardEvent) => {
    if (isOnEyes) {
      const removes = isShortcut(event, EDITOR_KEYS.removeEye) && eyes.chosen >= 0
      if (removes) removeChosen()
      return removes
    }
    // Everywhere else an arrow key has its own use.
    const arrow = event.target === ref.current ? ARROWS.get(event.key) : undefined
    if (isShortcut(event, EDITOR_KEYS.removeSpot) && spots.chosen >= 0) removeChosen()
    else if (isShortcut(event, EDITOR_KEYS.smaller)) spots.resizeBy(-SIZE_STEP)
    else if (isShortcut(event, EDITOR_KEYS.larger)) spots.resizeBy(SIZE_STEP)
    else if (arrow && !event.altKey && !event.ctrlKey && !event.metaKey) spots.nudge(...arrow, event.shiftKey)
    else return false
    return true
  }
  const onPartKey = (event: KeyboardEvent) =>
    part === 'masks' ? onMaskKey(event) : part === 'retouch' && onRetouchKey(event)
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
  const pickingNote = persons
    ? m.edit_persons_tap()
    : white.isOn
      ? m.edit_white_about()
      : tint.isOn
        ? m.edit_mask_tint_about()
        : aim.isOn &&
          (!aim.aimed
            ? m.edit_aim_about()
            : aim.aimed.map((name) => RANGE_NAMES[name]()).join(', ') || m.edit_aim_colourless())
  const counted = picture && <Histogram picture={picture} lut={lut} vignette={adjustments.vignette} />
  const states = now && source && (
    <EditHistory
      assetId={assetId}
      source={source}
      session={now}
      kept={hasVersions ? versions : undefined}
      onStep={(index) => {
        letGo()
        hush()
        update(wentTo(now, index))
        if (!wide) setShowsHistory(false)
      }}
      onEdit={({ edit, style }) => {
        hush()
        restore({ edit, style })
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
          inactive={!now || !(isSearching || subject.search || subject.choice || canUndo(now))}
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
                run: () => restore({ edit: UNEDITED }),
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
      {asset.isError || !isReadable || preview === 'failed' ? (
        <div className="flex flex-1 items-center justify-center p-4">
          {asset.isError ? (
            <LoadError error={asset.error} onRetry={() => void asset.refetch()} />
          ) : !isReadable ? (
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
              file={file}
              draft={seen}
              size={size}
              cropping={part === 'crop'}
              comparing={comparing && !isBare}
              photo={photo}
              healed={healed}
              ground={ground}
              // The browser scales the bare photo with other edges, which must not show as a look fades to nothing.
              lut={isPlain(colours) && !draft?.style ? undefined : lut}
              // Its red would hide the colours to choose from.
              masks={part === 'masks' && !persons ? { tool: masks, showsArea: !tint.isOn } : undefined}
              persons={persons}
              spots={part === 'retouch' && !isOnEyes && !comparing ? spots : undefined}
              eyes={part === 'retouch' && isOnEyes && !comparing ? eyes : undefined}
              image={image}
              onPick={
                persons
                  ? (place) => persons.choose(persons.at(place))
                  : white.isOn
                    ? white.pick
                    : tint.isOn
                      ? tint.pick
                      : undefined
              }
              aim={aim.isOn ? aim : undefined}
              magnifier={part === 'detail' && !comparing ? magnifier : undefined}
              caption={
                <div className="flex items-center justify-center gap-2">
                  <p role="status" className="min-h-5 text-center text-xs text-muted-foreground tabular-nums">
                    {made?.missing === 'look'
                      ? m.edit_look_missing()
                      : made?.missing === 'subject'
                        ? m.edit_subject_missing()
                        : cut && m.info_pixels({ width: cut.width, height: cut.height })}
                  </p>
                  {made?.missing === 'subject' && (
                    <Button variant="outline" size="sm" onClick={retry}>
                      {m.error_retry()}
                    </Button>
                  )}
                </div>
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
              show(PARTS.find(({ value }) => value === next)?.value ?? 'looks')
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
                assetId={assetId}
                draft={draft}
                size={size}
                tool={masks}
                tint={(server.data?.editing ?? 0) >= MASK_COLOURS ? tint : undefined}
                joins={editing >= MASK_SHAPES}
                subject={subject}
                persons={persons}
                offers={offers}
                onSettle={settle}
                onGone={() => ref.current?.focus()}
              />
            </TabsContent>
            <TabsContent value="retouch" className={PANEL}>
              <RetouchControls
                spots={spots}
                eyes={(server.data?.editing ?? 0) >= EYES_SINCE ? eyes : undefined}
                isOnEyes={isOnEyes}
                disabled={disabled}
                onEyes={setIsOnEyes}
                onRemove={removeChosen}
              />
            </TabsContent>
            <TabsContent value="looks" className={PANEL}>
              {(improves.sky || improves.subject) && (
                <ImprovementChips
                  improved={improved}
                  sky={improves.sky ? skyTool.sought : undefined}
                  somebody={improves.subject ? somebody : undefined}
                  onChoose={(next) => {
                    setImproved(next)
                    if (next === 'sky') skyTool.retry()
                    if (next === 'subject') somebody.ask()
                  }}
                />
              )}
              {improved === 'sky' ? (
                <ImprovementControls
                  key="sky"
                  {...improvement}
                  improved="sky"
                  label={m.edit_improve_sky()}
                  sought={skyTool.sought}
                  onRetry={skyTool.retry}
                />
              ) : improved === 'subject' ? (
                <ImprovementControls
                  key="subject"
                  {...improvement}
                  improved="subject"
                  label={somebodyName(somebody.isOfSubject)}
                  sought={somebody.sought}
                  choice={
                    draft &&
                    size &&
                    somebody.choices.length > 1 &&
                    somebody.choices.some(({ isFree }) => isFree) && (
                      <SomebodyChoice
                        assetId={assetId}
                        choices={somebody.choices}
                        chosen={somebody.subject}
                        draft={draft}
                        size={size}
                        disabled={disabled}
                        onChoose={improveOther}
                      />
                    )
                  }
                  onRetry={somebody.ask}
                />
              ) : (
                <LookControls
                  assetId={assetId}
                  source={source}
                  edit={settings && { ...settings, raw }}
                  style={draft?.style}
                  disabled={disabled}
                  hint={hasSkies && isAdmin && !improves.sky && <SkyHint isOff={!subjects} />}
                  onChange={lay}
                  onSettle={settle}
                />
              )}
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
/** From which on a mask can have further shapes, and all but a range. */
const MASK_SHAPES = 10
/** From which on a mask can be of the subject of the photo. */
const MASK_SUBJECTS = 14
/** From which on one can be of its sky. */
const MASK_SKY = 15
/** From which on one can be of one of its persons. */
const MASK_PERSONS = 16
/** From which on one can be of everyone in it. */
const MASK_EVERYONE = 17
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

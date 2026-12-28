import { Dialog as DialogPrimitive } from '@base-ui/react/dialog'
import { useQuery } from '@tanstack/react-query'
import { cn } from 'cn'
import {
  ChevronLeftIcon,
  ChevronRightIcon,
  ColumnsIcon,
  KeyboardIcon,
  PanelBottomIcon,
  SquareIcon,
  XIcon,
} from 'lucide-react'
import { type KeyboardEvent, useCallback, useRef, useState } from 'react'
import { type PanelSize, useDefaultLayout, usePanelRef } from 'react-resizable-panels'
import { toast } from 'sonner'

import { Media } from '@/components/viewer/media'
import { Stage } from '@/components/viewer/stage'
import { ToolbarButton } from '@/components/viewer/toolbar-button'
import { ShortcutsDialog } from '@/components/shortcuts'
import { EntryContextMenu } from '@/components/entry-menus'
import { MediaBadge } from '@/components/media-badge'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { ResizableHandle, ResizablePanel, ResizablePanelGroup } from '@/components/ui/resizable'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { ZoomControls } from '@/components/zoom/zoom-controls'
import { type PanePicture, ZoomPane } from '@/components/zoom/zoom-pane'
import { useFocusReturn } from '@/hooks/use-focus-return'
import { useIsMobile } from '@/hooks/use-media-query'
import type { ShortcutSection } from '@/hooks/use-shortcuts'
import { librariesQuery, originalUrl, uneditedPreviewUrl, uneditedThumbnailUrl } from '@/lib/api/endpoints'
import type { DuplicateAsset, DuplicateGroup } from '@/lib/api/schema.gen'
import { facts, formatName } from '@/lib/duplicates/facts'
import { isMenuKey, openContextMenu } from '@/lib/context-menu'
import { type Action, actionOf, stepCompared } from '@/lib/duplicates/keys'
import { HELP_KEY } from '@/lib/shortcuts'
import {
  DECODED,
  FIT,
  type Frame,
  STEP,
  TOGGLE_KEY,
  type View,
  actualScale,
  closeUpOf,
  toggle,
  zoomBy,
} from '@/lib/zoom'
import { formatWallClock } from '@/lib/format'
import { m } from '@/paraglide/messages'

import { decisionEntries } from './decision-entries'
import { FactTable } from './fact-table'
import { groupTitle, keepReasonText } from './group-text'
import { type Choice, useDecision } from './use-decision'

type Mode = 'side' | 'flip'

const COLUMNS: readonly (0 | 1)[] = [0, 1]

/** The fields' share of the height at first, and their smallest height in pixels before they collapse. */
const FACTS_DEFAULT = '25%'
const FACTS_MIN = 96

/**
 * A group of suggested duplicates on the whole screen: two of its assets side by side, or in one place to flip
 * between, zoomed and panned together, with their fields line by line under them. The user picks the asset to keep
 * and merges or dismisses here; then the next group opens.
 */
export function CompareView({
  group,
  trashDays,
  position,
  onPrevious,
  onNext,
  onDecided,
  onClose,
  choice,
  onChoose,
}: {
  group: DuplicateGroup
  trashDays: number
  choice: Choice
  onChoose: (change: Choice) => void
  /** Where the group is in the list, from 1, how many are loaded and whether more follow. */
  position: { index: number; count: number; more: boolean }
  /** Missing at the start of the list. */
  onPrevious: (() => void) | undefined
  /** Missing at the end of the list. */
  onNext: (() => void) | undefined
  /** Runs once the group was merged or dismissed, to show another. */
  onDecided: () => void
  onClose: () => void
}) {
  const popup = useRef<HTMLDivElement>(null)
  const focusReturn = useFocusReturn(popup)
  /** The photo compared with the one to keep, or the one of the two that shows. */
  const comparedPane = useRef<HTMLElement>(null)
  const libraries = useQuery(librariesQuery)
  const decision = useDecision(group, trashDays, choice, onChoose, onDecided)
  const ids = group.assets.map((asset) => asset.id)
  const [suggested] = group.assets
  const keep = decision.keep ?? suggested?.id ?? ''
  const [compared, setCompared] = useState(() => ids.find((id) => id !== keep) ?? keep)
  const mobile = useIsMobile()
  const [chosenMode, setMode] = useState<Mode>('side')
  const mode: Mode = mobile ? 'flip' : chosenMode
  const [flipped, setFlipped] = useState<0 | 1>(0)
  const [view, setView] = useState<View>(FIT)
  const [frame, setFrame] = useState<Frame>()
  const [showAll, setShowAll] = useState(false)
  const [help, setHelp] = useState(false)
  const onFrame = useCallback((next: Frame) => setFrame(next), [])
  // The split between the photos and the fields is kept between visits, collapsed or not.
  const layout = useDefaultLayout({ id: 'duplicates-compare', storage: localStorage })
  const factsPanel = usePanelRef()
  const [factsShown, setFactsShown] = useState(true)
  const onFactsResize = useCallback((size: PanelSize) => setFactsShown(size.asPercentage > 0), [])
  const toggleFacts = () => {
    const panel = factsPanel.current
    if (!panel) return
    if (!panel.isCollapsed()) return panel.collapse()
    panel.expand()
    // Collapsed when the comparison opened, it has no earlier size to return to and would open at its smallest.
    if (panel.getSize().inPixels <= FACTS_MIN) panel.resize(FACTS_DEFAULT)
  }

  const byId = (id: string) => group.assets.find((asset) => asset.id === id)
  const left = byId(keep)
  const right = byId(compared)
  if (!left || !right || !suggested) return null
  const pair: [DuplicateAsset, DuplicateAsset] = [left, right]
  const number = (asset: DuplicateAsset) => ids.indexOf(asset.id) + 1
  const zoomable = left.kind === 'image' && right.kind === 'image'
  const libraryName = (id: string) => {
    const library = libraries.data?.find((entry) => entry.id === id)
    return library?.kind === 'personal' ? m.library_personal() : (library?.name ?? (library && m.library_shared()))
  }

  const choose = (id: string) => {
    const asset = byId(id)
    if (!asset || !decision.keepable(asset)) return
    if (id === compared) setCompared(keep)
    decision.setKeep(id)
  }
  const zoom = (factor: number) => {
    if (frame) setView((current) => zoomBy(current, frame, factor))
  }

  const actual = frame ? actualScale(frame, left.shown.width ?? left.width ?? 0, window.devicePixelRatio || 1) : 1

  const run = (action: Action) => {
    switch (action.type) {
      case 'previousGroup':
        onPrevious?.()
        return
      case 'nextGroup':
        onNext?.()
        return
      case 'previousCompared':
      case 'nextCompared':
        setCompared(stepCompared(ids, keep, compared, action.type === 'nextCompared' ? 1 : -1))
        return
      case 'keep': {
        const id = ids[action.index]
        if (id) choose(id)
        return
      }
      case 'flip':
        if (mode === 'side') setMode('flip')
        else setFlipped((current) => (current === 0 ? 1 : 0))
        return
      case 'toggleMode':
        setMode(mode === 'side' ? 'flip' : 'side')
        return
      case 'zoomIn':
        zoom(STEP)
        return
      case 'zoomOut':
        zoom(1 / STEP)
        return
      case 'toggleFacts':
        toggleFacts()
        return
      case 'zoomReset':
        setView(FIT)
        return
      case 'zoomToggle':
        if (frame) setView((current) => toggle(current, frame, closeUpOf(actual)))
        return
      case 'merge':
        if (decision.canMerge) decision.merge()
        else if (!decision.pending) toast.info(decision.note)
        return
      case 'dismiss':
        if (!decision.pending) decision.dismiss()
        return
      case 'help':
        setHelp(true)
        return
    }
  }

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.target instanceof HTMLMediaElement) return
    // Keys in a field, a menu, a list or the splitter belong to it; a focused button or radio takes Space for itself.
    if (
      event.target instanceof Element &&
      event.target.closest('input, textarea, [role="menu"], [role="listbox"], [role="separator"]')
    )
      return
    if (event.key === ' ' && event.target instanceof Element && event.target.closest('button, [role="radio"]')) return
    if (!event.defaultPrevented && isMenuKey(event) && comparedPane.current) {
      event.preventDefault()
      openContextMenu(comparedPane.current)
      return
    }
    const action = actionOf(event)
    if (!action) return
    event.preventDefault()
    run(action)
  }

  const title = groupTitle(group)
  const reason = keepReasonText(group.keepReason)
  const rows = facts(pair, group.keepReason, { libraryName })
  const preferred = suggested.id === left.id ? 0 : suggested.id === right.id ? 1 : undefined
  const headings: [string, string] = [
    m.duplicates_asset_number({ number: number(left) }),
    m.duplicates_asset_number({ number: number(right) }),
  ]

  return (
    <DialogPrimitive.Root open onOpenChange={(open) => !open && onClose()}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Popup
          ref={popup}
          aria-label={title}
          initialFocus={popup}
          finalFocus={false}
          onKeyDown={onKeyDown}
          {...focusReturn}
          className="fixed inset-0 z-50 flex flex-col overflow-hidden bg-background text-foreground outline-none"
        >
          <DialogPrimitive.Title className="sr-only">{title}</DialogPrimitive.Title>
          <header className="flex shrink-0 items-center gap-1 border-b px-2 py-2 sm:gap-2 sm:px-3">
            <ToolbarButton label={m.ui_close()} onClick={onClose}>
              <XIcon />
            </ToolbarButton>
            <div className="flex min-w-0 flex-1 flex-col px-1">
              <span className="truncate font-medium">{title}</span>
              <span className="text-xs text-muted-foreground tabular-nums">
                {position.more
                  ? m.duplicates_position_more({ index: position.index, count: position.count })
                  : m.duplicates_position({ index: position.index, count: position.count })}
              </span>
            </div>
            <ToolbarButton
              label={m.duplicates_previous_group()}
              shortcut="ArrowLeft"
              disabled={!onPrevious}
              onClick={() => onPrevious?.()}
            >
              <ChevronLeftIcon />
            </ToolbarButton>
            <ToolbarButton
              label={m.duplicates_next_group()}
              shortcut="ArrowRight"
              disabled={!onNext}
              onClick={() => onNext?.()}
            >
              <ChevronRightIcon />
            </ToolbarButton>
            {!mobile && (
              <ToggleGroup
                aria-label={m.duplicates_mode()}
                value={[mode]}
                onValueChange={(value: string[]) => {
                  const [chosen] = value
                  if (chosen === 'side' || chosen === 'flip') setMode(chosen)
                }}
                variant="outline"
                spacing={0}
              >
                <ToggleGroupItem value="side" aria-label={m.duplicates_mode_side()} aria-keyshortcuts="F">
                  <ColumnsIcon />
                  <span className="max-lg:sr-only">{m.duplicates_mode_side()}</span>
                </ToggleGroupItem>
                <ToggleGroupItem value="flip" aria-label={m.duplicates_mode_flip()} aria-keyshortcuts="F">
                  <SquareIcon />
                  <span className="max-lg:sr-only">{m.duplicates_mode_flip()}</span>
                </ToggleGroupItem>
              </ToggleGroup>
            )}
            {zoomable && (
              <ZoomControls
                scale={view.scale}
                actual={actual}
                onZoom={zoom}
                onReset={() => setView(FIT)}
                resetKey="0"
              />
            )}
            <ToolbarButton label={m.duplicates_facts_toggle()} shortcut="I" pressed={factsShown} onClick={toggleFacts}>
              <PanelBottomIcon />
            </ToolbarButton>
            <div className="max-sm:hidden">
              <ToolbarButton label={m.shortcuts_title()} shortcut={HELP_KEY} onClick={() => setHelp(true)}>
                <KeyboardIcon />
              </ToolbarButton>
            </div>
            <ShortcutsDialog
              open={help}
              onOpenChange={setHelp}
              sections={[shortcuts()]}
              note={m.duplicates_shortcuts_mouse()}
            />
          </header>

          <ResizablePanelGroup
            orientation="vertical"
            defaultLayout={layout.defaultLayout}
            onLayoutChanged={layout.onLayoutChanged}
            className="min-h-0 flex-1"
          >
            <ResizablePanel
              id="photos"
              minSize="30%"
              className={cn('grid gap-px bg-border', mode === 'side' ? 'grid-cols-2' : 'grid-cols-1')}
            >
              {COLUMNS.map((column) => {
                const asset = pair[column]
                const label = paneLabel(asset, number(asset), asset.id === keep, asset.id === suggested.id)
                // Both panes stay mounted in flip mode, so flipping shows decoded pixels at once.
                const hidden = mode === 'flip' && column !== flipped
                return (
                  <EntryContextMenu
                    key={column}
                    groups={decisionEntries(decision, {
                      keep:
                        asset.id !== keep && decision.keepable(asset)
                          ? { run: () => choose(asset.id), shortcut: String(number(asset)) }
                          : undefined,
                      merging: 'M',
                      dismissing: 'D',
                    })}
                    render={
                      <section
                        ref={column === (mode === 'flip' ? flipped : 1) ? comparedPane : undefined}
                        aria-label={label}
                        inert={hidden}
                        className={cn(
                          'relative flex min-h-0 flex-col bg-background',
                          mode === 'flip' && 'col-start-1 row-start-1',
                          hidden && 'invisible',
                        )}
                      />
                    }
                  >
                    <div className="flex h-9 shrink-0 items-center gap-2 px-3 text-sm">
                      <MediaBadge>{number(asset)}</MediaBadge>
                      <span className="truncate text-muted-foreground">
                        {[
                          formatName(asset),
                          asset.width && asset.height ? `${asset.width} × ${asset.height}` : undefined,
                        ]
                          .filter(Boolean)
                          .join(' · ')}
                      </span>
                      {asset.edited && <Badge variant="secondary">{m.duplicates_edited()}</Badge>}
                      <span className="flex-1" />
                      {asset.id === suggested.id && (
                        <span className="text-xs whitespace-nowrap text-muted-foreground">
                          {m.duplicates_suggested({ reason })}
                        </span>
                      )}
                      {asset.id === keep ? (
                        <span className="text-xs font-medium whitespace-nowrap text-primary">
                          {m.duplicates_keeping()}
                        </span>
                      ) : (
                        <Button
                          variant="outline"
                          size="xs"
                          disabled={decision.pending || !decision.keepable(asset)}
                          aria-keyshortcuts={String(number(asset))}
                          onClick={() => choose(asset.id)}
                        >
                          {m.duplicates_keep_this()}
                        </Button>
                      )}
                    </div>
                    <div className="relative min-h-0 flex-1">
                      {zoomable ? (
                        <ZoomPane
                          key={asset.id}
                          picture={panePicture(asset)}
                          view={view}
                          setView={setView}
                          onFrame={column === 0 ? onFrame : undefined}
                          label={label}
                        />
                      ) : (
                        // A hidden video would keep playing, so only images stay mounted while flipped away.
                        !hidden && (
                          <Media
                            key={asset.id}
                            assetId={asset.id}
                            kind={asset.kind}
                            still={<Stage assetId={asset.id} />}
                          />
                        )
                      )}
                    </div>
                  </EntryContextMenu>
                )
              })}
            </ResizablePanel>
            <ResizableHandle withHandle aria-label={m.duplicates_facts_resize()} />
            <ResizablePanel
              id="facts"
              panelRef={factsPanel}
              defaultSize={FACTS_DEFAULT}
              minSize={FACTS_MIN}
              maxSize="70%"
              collapsible
              onResize={onFactsResize}
            >
              <div className="h-full overflow-y-auto px-2 py-3 sm:px-4">
                <FactTable
                  facts={rows}
                  headings={headings}
                  preferred={preferred}
                  reason={reason}
                  showAll={showAll}
                  onShowAll={setShowAll}
                  shown={mode === 'flip' ? flipped : undefined}
                />
              </div>
            </ResizablePanel>
          </ResizablePanelGroup>

          <footer className="flex shrink-0 flex-wrap items-center gap-x-4 gap-y-2 border-t px-3 py-2 sm:px-4">
            <RadioGroup
              value={keep}
              onValueChange={(value: string) => choose(value)}
              aria-label={m.duplicates_keep_legend()}
              className="flex w-auto flex-wrap gap-2"
            >
              {group.assets.map((asset) => (
                <Choice
                  key={asset.id}
                  asset={asset}
                  number={number(asset)}
                  compared={asset.id === compared || asset.id === keep}
                  keepable={decision.keepable(asset)}
                  disabled={decision.pending}
                  onCompare={() => {
                    if (asset.id !== keep) setCompared(asset.id)
                  }}
                />
              ))}
            </RadioGroup>
            {group.captionChoices.length > 0 && (
              <Pick
                label={m.duplicates_caption_legend()}
                value={decision.captionFrom}
                onChange={decision.setCaptionFrom}
                disabled={decision.pending}
                items={group.captionChoices.map((id) => ({ value: id, label: byId(id)?.caption ?? '' }))}
              />
            )}
            {group.captureChoices.length > 0 && (
              <Pick
                label={m.duplicates_capture_legend()}
                value={decision.captureFrom}
                onChange={decision.setCaptureFrom}
                disabled={decision.pending}
                items={group.captureChoices.map((id) => {
                  const capture = byId(id)?.capture
                  return { value: id, label: capture ? formatWallClock(capture.local) : '' }
                })}
              />
            )}
            <p className="min-w-48 flex-1 text-sm text-pretty text-muted-foreground">{decision.note}</p>
            <div className="flex gap-2">
              <Button variant="outline" disabled={decision.pending} aria-keyshortcuts="D" onClick={decision.dismiss}>
                {m.duplicates_dismiss()}
              </Button>
              <Button disabled={!decision.canMerge} aria-keyshortcuts="M" onClick={decision.merge}>
                {m.duplicates_merge()}
              </Button>
            </div>
          </footer>
        </DialogPrimitive.Popup>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  )
}

/** Its picture without the edit made of it, whose detail is what duplicates are compared by. */
const panePicture = ({ id, shown, width, height, thumbhash }: DuplicateAsset): PanePicture => ({
  thumbnail: uneditedThumbnailUrl(id),
  preview: uneditedPreviewUrl(id),
  thumbhash,
  pixels: { width: shown.width ?? width ?? 0, height: shown.height ?? height ?? 0 },
  full:
    shown.mimeType && DECODED.has(shown.mimeType)
      ? { mimeType: shown.mimeType, url: originalUrl(id, shown.resourceId) }
      : undefined,
})

const paneLabel = (asset: DuplicateAsset, number: number, kept: boolean, suggested: boolean) =>
  [
    m.duplicates_asset_number({ number }),
    formatName(asset),
    kept ? m.duplicates_keeping() : undefined,
    suggested ? m.duplicates_suggested_short() : undefined,
  ]
    .filter(Boolean)
    .join(', ')

/** An asset of the group in the footer: its thumbnail compares it, its radio keeps it. */
function Choice({
  asset,
  number,
  compared,
  keepable,
  disabled,
  onCompare,
}: {
  asset: DuplicateAsset
  number: number
  compared: boolean
  keepable: boolean
  disabled: boolean
  onCompare: () => void
}) {
  return (
    <div className="flex items-center gap-1.5 rounded-xl p-1 ring-1 ring-border has-data-checked:ring-2 has-data-checked:ring-primary">
      <button
        type="button"
        aria-pressed={compared}
        aria-label={m.duplicates_compare_asset({ number })}
        onClick={onCompare}
        className="relative size-10 overflow-hidden rounded-lg bg-muted outline-none focus-visible:ring-3 focus-visible:ring-ring/30 aria-pressed:ring-2 aria-pressed:ring-foreground/40"
      >
        <img src={uneditedThumbnailUrl(asset.id)} alt="" draggable={false} className="size-full object-cover" />
        <span className="absolute right-0.5 bottom-0.5 rounded-sm bg-scrim px-1 text-[0.625rem] leading-4 font-semibold text-scrim-foreground">
          {number}
        </span>
      </button>
      <RadioGroupItem
        value={asset.id}
        disabled={disabled || !keepable}
        aria-label={m.duplicates_keep_asset({ description: m.duplicates_asset_number({ number }) })}
        aria-keyshortcuts={String(number)}
      />
    </div>
  )
}

function Pick({
  label,
  value,
  onChange,
  items,
  disabled,
}: {
  label: string
  value: string | undefined
  onChange: (value: string) => void
  items: { value: string; label: string }[]
  disabled: boolean
}) {
  return (
    <Select
      items={items}
      value={value ?? null}
      onValueChange={(next: string | null) => {
        if (next) onChange(next)
      }}
      disabled={disabled}
    >
      <SelectTrigger aria-label={label} className="max-w-64 min-w-40">
        <SelectValue placeholder={label} />
      </SelectTrigger>
      <SelectContent>
        {items.map((item) => (
          <SelectItem key={item.value} value={item.value}>
            {item.label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  )
}

/** The shortcuts of the comparison, for their overview. */
const shortcuts = (): ShortcutSection => ({
  title: m.duplicates_compare(),
  items: [
    { keys: ['ArrowLeft', 'ArrowRight'], label: m.duplicates_key_groups() },
    { keys: ['ArrowUp', 'ArrowDown'], label: m.duplicates_key_compared() },
    { keys: ['1–9'], label: m.duplicates_key_keep() },
    { keys: ['Space'], label: m.duplicates_key_flip() },
    { keys: ['F'], label: m.duplicates_key_mode() },
    { keys: ['+', '-', '0', TOGGLE_KEY], label: m.zoom_keys() },
    { keys: ['I'], label: m.duplicates_key_facts() },
    { keys: ['M'], label: m.duplicates_merge() },
    { keys: ['D'], label: m.duplicates_dismiss() },
    { keys: ['Escape'], label: m.ui_close() },
  ],
})

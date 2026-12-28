import { assetShortcuts } from '@/components/selection/asset-keys'
import type { ShortcutSection } from '@/hooks/use-shortcuts'
import { COMPARE_KEY } from '@/lib/comparison'
import { SELECT_ALL_KEY } from '@/lib/selection'
import { SLIDESHOW_KEY } from '@/lib/slideshow'
import { m } from '@/paraglide/messages'

const ARROWS = ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown']

const tiles = (...more: ShortcutSection['items']): ShortcutSection => ({
  title: m.shortcuts_grid(),
  items: [
    { keys: ARROWS, label: m.shortcuts_move() },
    { keys: ['Space'], label: m.shortcuts_pick() },
    { keys: ['Shift+Space', 'Shift+ArrowRight'], label: m.shortcuts_pick_range() },
    { keys: [SELECT_ALL_KEY], label: m.selection_all() },
    { keys: ['Escape'], label: m.selection_clear() },
    ...more,
  ],
})
const open = (): ShortcutSection['items'] => [
  { keys: ['Enter'], label: m.shortcuts_open() },
  { keys: [SLIDESHOW_KEY], label: m.slideshow() },
  { keys: [COMPARE_KEY], label: m.compare() },
]

/** The shortcuts of a grid whose tiles can only be picked, as in the trash. */
export const tileShortcuts = () => [tiles()]

/** Those of what the user hides, which opens but has none of the actions elsewhere. */
export const hiddenGridShortcuts = () => [tiles({ keys: ['Enter'], label: m.shortcuts_open() })]

/** Those of a grid whose photos and videos open and take actions. */
export const assetGridShortcuts = () => [tiles(...open()), assetShortcuts()]

/** Those of a timeline, whose tiles also grow and shrink. */
export const timelineShortcuts = () => [
  tiles(...open(), { keys: ['+', '-'], label: m.shortcuts_tile_size() }),
  assetShortcuts(),
]

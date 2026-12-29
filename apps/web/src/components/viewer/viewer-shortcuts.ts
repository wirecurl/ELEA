import { PEEK_KEY } from '@/components/photo-edit/use-peek'
import { assetShortcuts } from '@/components/selection/asset-keys'
import type { ShortcutSection } from '@/hooks/use-shortcuts'
import { COMPARE_KEY } from '@/lib/comparison'
import { HELP_KEY } from '@/lib/shortcuts'
import { SLIDESHOW_KEY } from '@/lib/slideshow'
import { TOGGLE_KEY } from '@/lib/zoom'
import { m } from '@/paraglide/messages'

import { playerShortcuts } from './player'
import { SIDE_BY_SIDE_KEY } from './side-by-side'
import { FACE_KEYS } from './use-face-tools'
import { TEXT_KEY } from './use-text-tools'
import { VERSIONS_KEY } from './use-versions'

export const INFO_KEY = 'I'

/** The shortcuts of the viewer, for their overview. */
export const viewerShortcuts = (): ShortcutSection[] => [
  {
    title: m.shortcuts_viewer(),
    items: [
      { keys: ['ArrowLeft', 'ArrowRight'], label: m.shortcuts_step() },
      { keys: [PEEK_KEY], label: m.shortcuts_original() },
      { keys: [SIDE_BY_SIDE_KEY], label: m.viewer_side_by_side() },
      { keys: [VERSIONS_KEY], label: m.versions() },
      { keys: [COMPARE_KEY], label: m.compare_nearby() },
      { keys: ['+', '-', TOGGLE_KEY], label: m.zoom_keys_close() },
      { keys: [SLIDESHOW_KEY], label: m.slideshow() },
      { keys: [INFO_KEY], label: m.viewer_info() },
      { keys: [TEXT_KEY], label: m.viewer_text() },
      { keys: [FACE_KEYS.names], label: m.viewer_names() },
      { keys: [FACE_KEYS.add], label: m.face_add() },
      { keys: ['Shift+F10'], label: m.shortcuts_menu() },
      { keys: [HELP_KEY], label: m.shortcuts_title() },
      { keys: ['Escape'], label: m.ui_close() },
    ],
  },
  playerShortcuts(),
  assetShortcuts(),
]

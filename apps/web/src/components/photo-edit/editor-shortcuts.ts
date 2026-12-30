import type { ShortcutSection } from '@/hooks/use-shortcuts'
import { ASSET_KEYS } from '@/components/selection/asset-keys'
import { HELP_KEY } from '@/lib/shortcuts'
import { TOGGLE_KEY } from '@/lib/zoom'
import { m } from '@/paraglide/messages'

import { PEEK_KEY } from './use-peek'

export const EDITOR_KEYS = {
  turnRight: 'R',
  turnLeft: 'Shift+R',
  mirror: 'M',
  level: 'A',
  white: 'W',
  history: 'H',
  removeMask: 'Delete',
  removeSpot: 'Delete',
  removeEye: 'Delete',
  brush: 'B',
  erase: 'X',
  smaller: ',',
  larger: '.',
  undo: 'Control+Z',
  redo: 'Control+Shift+Z Control+Y',
}

/** The shortcuts of the photo editor, for their overview. */
export const editorShortcuts = (): ShortcutSection => ({
  title: m.edit_title(),
  items: [
    { keys: [PEEK_KEY], label: m.shortcuts_original() },
    { keys: [EDITOR_KEYS.turnRight, EDITOR_KEYS.turnLeft], label: m.shortcuts_turn() },
    { keys: [EDITOR_KEYS.mirror], label: m.edit_mirror() },
    { keys: [EDITOR_KEYS.level], label: m.edit_automatic() },
    { keys: [EDITOR_KEYS.white], label: m.edit_white_pick() },
    { keys: [ASSET_KEYS.copyColour], label: m.action_colour_copy() },
    { keys: [ASSET_KEYS.pasteColour], label: m.action_colour_paste() },
    { keys: [EDITOR_KEYS.removeMask], label: m.shortcuts_mask_delete() },
    { keys: [EDITOR_KEYS.removeSpot], label: m.edit_spot_delete() },
    { keys: [EDITOR_KEYS.removeEye], label: m.edit_eye_delete() },
    { keys: ['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'], label: m.shortcuts_spot_source() },
    { keys: [EDITOR_KEYS.brush], label: m.edit_brush() },
    { keys: [EDITOR_KEYS.erase], label: m.edit_brush_switch() },
    { keys: [EDITOR_KEYS.smaller, EDITOR_KEYS.larger], label: m.edit_brush_size() },
    { keys: [EDITOR_KEYS.undo], label: m.edit_undo() },
    { keys: [EDITOR_KEYS.redo], label: m.edit_redo() },
    { keys: [EDITOR_KEYS.history], label: m.history_title() },
    { keys: ['+', '-', '0', TOGGLE_KEY], label: m.zoom_keys() },
    { keys: [HELP_KEY], label: m.shortcuts_title() },
    { keys: ['Escape'], label: m.ui_cancel() },
  ],
})

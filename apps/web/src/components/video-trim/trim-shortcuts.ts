import type { ShortcutSection } from '@/hooks/use-shortcuts'
import { HELP_KEY } from '@/lib/shortcuts'
import { m } from '@/paraglide/messages'

export const TRIM_KEYS = {
  start: 'I',
  end: 'O',
  history: 'H',
  undo: 'Control+Z',
  redo: 'Control+Shift+Z Control+Y',
}

/** The shortcuts of the editor that trims videos, for their overview. */
export const trimShortcuts = (): ShortcutSection => ({
  title: m.trim_title(),
  items: [
    { keys: ['Space'], label: m.shortcuts_play() },
    { keys: [TRIM_KEYS.start], label: m.trim_start_here() },
    { keys: [TRIM_KEYS.end], label: m.trim_end_here() },
    { keys: [TRIM_KEYS.undo], label: m.edit_undo() },
    { keys: [TRIM_KEYS.redo], label: m.edit_redo() },
    { keys: [TRIM_KEYS.history], label: m.history_title() },
    { keys: [HELP_KEY], label: m.shortcuts_title() },
    { keys: ['Escape'], label: m.ui_cancel() },
  ],
})

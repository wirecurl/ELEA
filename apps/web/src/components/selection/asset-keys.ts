import { m } from '@/paraglide/messages'

/** The keys that act on photos and videos, in the viewer, on a selection and on the focused tile. */
export const ASSET_KEYS = {
  favourite: 'F',
  edit: 'E',
  turnRight: 'R',
  turnLeft: 'Shift+R',
  copyColour: 'C Control+C',
  pasteColour: 'V Control+V',
  captureTime: 'T',
  location: 'L',
  trash: 'Delete',
}

/** The digits that give stars, and the one that takes them away. */
export const STARS = ['1–5', '0']

/** What the keys that act on them do, for the overview of the shortcuts. */
export const assetShortcuts = () => ({
  title: m.shortcuts_photos(),
  items: [
    { keys: [ASSET_KEYS.favourite], label: m.shortcuts_favourite() },
    { keys: STARS, label: m.shortcuts_stars() },
    { keys: [ASSET_KEYS.edit], label: m.action_edit() },
    { keys: [ASSET_KEYS.turnRight, ASSET_KEYS.turnLeft], label: m.shortcuts_turn() },
    { keys: [ASSET_KEYS.copyColour], label: m.action_colour_copy() },
    { keys: [ASSET_KEYS.pasteColour], label: m.action_colour_paste() },
    { keys: [ASSET_KEYS.captureTime], label: m.action_correct_time() },
    { keys: [ASSET_KEYS.location], label: m.action_correct_location() },
    { keys: [ASSET_KEYS.trash], label: m.action_trash() },
  ],
})

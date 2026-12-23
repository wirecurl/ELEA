/** Whether the viewer shows who is where in a photo, per browser. */
const NAMES_STORAGE_KEY = 'elea-names'

/** The saved choice, or off when there is none or storage is unavailable (private mode, blocked site data). */
export function loadNamesShown(): boolean {
  try {
    return localStorage.getItem(NAMES_STORAGE_KEY) === 'shown'
  } catch {
    return false
  }
}

/** Saves the choice; without storage it lasts until the viewer is closed. */
export function saveNamesShown(shown: boolean): void {
  try {
    if (shown) localStorage.setItem(NAMES_STORAGE_KEY, 'shown')
    else localStorage.removeItem(NAMES_STORAGE_KEY)
  } catch {
    // Storage is unavailable; the choice still applies to this viewer.
  }
}

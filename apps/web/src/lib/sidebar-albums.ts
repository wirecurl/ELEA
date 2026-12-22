const STORAGE_KEY = 'elea-sidebar-albums'

/** Whether the sidebar lists the albums: it does unless the user folded them away in this browser. */
export function loadAlbumsShown(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) !== 'hidden'
  } catch {
    return true
  }
}

/** Saves the choice; without storage it lasts until the page is reloaded. */
export function saveAlbumsShown(shown: boolean): void {
  try {
    if (shown) localStorage.removeItem(STORAGE_KEY)
    else localStorage.setItem(STORAGE_KEY, 'hidden')
  } catch {
    // Storage is unavailable; the choice still applies to this page.
  }
}

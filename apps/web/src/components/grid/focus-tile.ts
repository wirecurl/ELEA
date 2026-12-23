/** Focuses a tile, unless a dialog such as the viewer is over the page: that keeps the focus and so its keys. */
export function focusTile(tile: HTMLElement) {
  if (!tile.closest('[aria-hidden="true"]')) tile.focus({ preventScroll: true })
}

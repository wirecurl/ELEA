/** What the app in another tab says once the area of what the user hides was closed there. */
export function lockInAnotherTab() {
  const tab = new BroadcastChannel('hidden-locked')
  tab.postMessage(null)
  tab.close()
}

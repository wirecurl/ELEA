import { Spinner } from '@/components/ui/spinner'
import { m } from '@/paraglide/messages'

export type Load = 'idle' | 'loading' | 'loaded' | 'failed'

/** Says whether a pane shows all pixels of the photo, while it loads, or why it stays with the preview. */
export function Resolution({ state }: { state: Load | 'unsupported' }) {
  if (state === 'idle') return null
  const text = {
    loading: m.zoom_full_loading(),
    loaded: m.zoom_full_shown(),
    failed: m.zoom_full_failed(),
    unsupported: m.zoom_full_unsupported(),
  }[state]
  return (
    <p
      role="status"
      className="pointer-events-none absolute bottom-2 left-2 flex items-center gap-1.5 rounded-full bg-scrim px-2.5 py-1 text-xs text-scrim-foreground backdrop-blur-sm"
    >
      {state === 'loading' && <Spinner aria-hidden className="size-3" />}
      {text}
    </p>
  )
}

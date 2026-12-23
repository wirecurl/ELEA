import { Toaster as Sonner, type ToasterProps } from 'sonner'
import { CircleCheckIcon, InfoIcon, TriangleAlertIcon, OctagonXIcon, Loader2Icon } from 'lucide-react'

import { useTheme } from '@/hooks/use-theme'

const Toaster = ({ ...props }: ToasterProps) => {
  const { theme } = useTheme()

  return (
    // A button goes with its toast. Giving the focus up before has the toaster return it to where it was, such as the
    // viewer with its keys; it would else do so only once its last toast is gone.
    <div className="contents" onClick={({ target }) => target instanceof Element && target.closest('button')?.blur()}>
      <Sonner
        theme={theme}
        // Above the selection bar, which lies at the same edge.
        className="toaster group in-[body:has([data-selection-bar])]:[--mobile-offset-bottom:--spacing(22)]! in-[body:has([data-selection-bar])]:[--offset-bottom:--spacing(22)]!"
        icons={{
          success: <CircleCheckIcon className="size-4" />,
          info: <InfoIcon className="size-4" />,
          warning: <TriangleAlertIcon className="size-4" />,
          error: <OctagonXIcon className="size-4" />,
          loading: <Loader2Icon className="size-4 animate-spin" />,
        }}
        style={{
          '--normal-bg': 'var(--popover)',
          '--normal-text': 'var(--popover-foreground)',
          '--normal-border': 'var(--border)',
          '--border-radius': 'var(--radius)',
        }}
        toastOptions={{
          classNames: {
            toast: 'cn-toast',
            actionButton: 'h-7! rounded-full! bg-primary! px-3! text-primary-foreground!',
          },
        }}
        {...props}
      />
    </div>
  )
}

export { Toaster }

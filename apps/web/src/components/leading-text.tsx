import { mergeProps } from '@base-ui/react/merge-props'
import { useRender } from '@base-ui/react/use-render'
import { cn } from 'cn'
import { ChevronRightIcon, type LucideIcon } from 'lucide-react'

/** Information that leads on: to the page of the link in `render`, or to what a press opens. */
export function LeadingText({
  icon: Icon,
  className,
  render = <button type="button" />,
  children,
  ...props
}: useRender.ComponentProps<'button'> & { icon?: LucideIcon }) {
  return useRender({
    render,
    props: mergeProps<'button'>(
      {
        // Reaches past its line, which is too low for a finger.
        className: cn(
          'relative inline-flex max-w-full items-center gap-1 rounded-sm text-left text-sm text-muted-foreground outline-none after:absolute after:inset-x-0 after:-inset-y-2 hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring [&_svg]:size-3.5 [&_svg]:shrink-0',
          className,
        ),
        children: (
          <>
            {Icon && <Icon aria-hidden />}
            <span className="min-w-0">{children}</span>
            <ChevronRightIcon aria-hidden />
          </>
        ),
      },
      props,
    ),
  })
}

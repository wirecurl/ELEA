import { ChevronDownIcon, Undo2Icon } from 'lucide-react'
import { type ReactNode, useState } from 'react'

import { ActionButton } from '@/components/selection/action-button'
import { Button } from '@/components/ui/button'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { m } from '@/paraglide/messages'

/**
 * Controls under a name that opens them; with settings of their own, a button beside it sets those back. What stands
 * `beside` it, too, shows only once it is open.
 */
export function EditSection({
  name,
  changed,
  onReset,
  beside,
  children,
}: {
  name: string
  changed: boolean
  onReset: () => void
  beside?: ReactNode
  children: ReactNode
}) {
  const [isOpen, setIsOpen] = useState(false)
  return (
    <Collapsible open={isOpen} onOpenChange={setIsOpen} className="flex flex-col border-t pt-1">
      <div className="flex items-center gap-1">
        <CollapsibleTrigger render={<Button variant="ghost" className="group flex-1 justify-between px-2" />}>
          <span className="flex items-center gap-2">
            {name}
            {changed && <span aria-hidden className="size-1.5 rounded-full bg-primary" />}
          </span>
          <ChevronDownIcon className="transition-transform group-data-panel-open:rotate-180 motion-reduce:transition-none" />
        </CollapsibleTrigger>
        {isOpen && beside}
        {changed && <ActionButton label={m.edit_section_reset({ name })} icon={Undo2Icon} onClick={onReset} />}
      </div>
      <CollapsibleContent className="flex flex-col gap-2 pt-2 pb-3">{children}</CollapsibleContent>
    </Collapsible>
  )
}

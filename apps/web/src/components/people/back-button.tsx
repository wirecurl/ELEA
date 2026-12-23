import { Link } from '@tanstack/react-router'
import { ChevronLeftIcon } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import type { TimelineScope } from '@/lib/api/schema.gen'
import { searchOf } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

/** Leads back to all people. */
export function BackButton({ scope = 'all' }: { scope?: TimelineScope }) {
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <Button
            variant="ghost"
            size="icon"
            aria-label={m.person_back()}
            nativeButton={false}
            render={<Link to="/people" search={searchOf(scope)} />}
          />
        }
      >
        <ChevronLeftIcon />
      </TooltipTrigger>
      <TooltipContent>{m.person_back()}</TooltipContent>
    </Tooltip>
  )
}

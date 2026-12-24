import { Link } from '@tanstack/react-router'
import { ChevronLeftIcon } from 'lucide-react'

import { IconLink } from '@/components/icon-button'
import type { TimelineScope } from '@/lib/api/schema.gen'
import { searchOf } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

/** Leads back to all people. */
export function BackButton({ scope = 'all' }: { scope?: TimelineScope }) {
  return (
    <IconLink label={m.person_back()} render={<Link to="/people" search={searchOf(scope)} />}>
      <ChevronLeftIcon />
    </IconLink>
  )
}

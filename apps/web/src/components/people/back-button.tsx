import { Link } from '@tanstack/react-router'
import { ChevronLeftIcon } from 'lucide-react'

import { IconLink } from '@/components/icon-button'
import { m } from '@/paraglide/messages'

/** Leads back to all people. */
export function BackButton() {
  return (
    <IconLink label={m.person_back()} render={<Link to="/people" />}>
      <ChevronLeftIcon />
    </IconLink>
  )
}

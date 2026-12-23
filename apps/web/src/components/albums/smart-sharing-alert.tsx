import { FunnelIcon, ShieldAlertIcon } from 'lucide-react'

import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { m } from '@/paraglide/messages'

/** What sharing a smart album means, or why it is not possible. */
export function SmartSharingAlert({ blocked }: { blocked: boolean }) {
  return blocked ? (
    <Alert>
      <ShieldAlertIcon />
      <AlertTitle>{m.smart_blocked_title()}</AlertTitle>
      <AlertDescription>{m.smart_blocked_description()}</AlertDescription>
    </Alert>
  ) : (
    <Alert>
      <FunnelIcon />
      <AlertTitle>{m.smart_share_title()}</AlertTitle>
      <AlertDescription>{m.smart_share_description()}</AlertDescription>
    </Alert>
  )
}

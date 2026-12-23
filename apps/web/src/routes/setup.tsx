import { createFileRoute, redirect } from '@tanstack/react-router'

import { AuthLayout } from '@/components/auth-layout'
import { Step } from '@/components/step'
import { Card, CardContent } from '@/components/ui/card'
import { serverInfoQuery } from '@/lib/api/endpoints'
import { PRODUCT_NAME } from '@/lib/product'
import { m } from '@/paraglide/messages'

const INVITE_ADMIN = 'elea-server invite-admin'
const INVITE_ADMIN_DOCKER = `docker exec <container> ${INVITE_ADMIN}`
const RESTORE = 'elea-server restore <snapshot>'

/** Shown while the server has no account yet: how to create the first one, or to restore a backup. */
export const Route = createFileRoute('/setup')({
  beforeLoad: async ({ context: { queryClient } }) => {
    // Fetched fresh, so a server set up in the meantime leads straight on.
    const server = await queryClient.fetchQuery(serverInfoQuery)
    if (!server.needsSetup) throw redirect({ to: '/' })
  },
  component: Setup,
})

function Command({ children }: { children: string }) {
  return (
    <pre className="rounded-xl bg-muted px-3 py-2 font-mono text-sm whitespace-pre-wrap wrap-anywhere">
      <code>{children}</code>
    </pre>
  )
}

function Setup() {
  return (
    <AuthLayout title={m.setup_title({ product: PRODUCT_NAME })} description={m.setup_description()}>
      <Card>
        <CardContent>
          <ol className="flex flex-col gap-6">
            <Step number={1}>
              <p>{m.setup_step_run()}</p>
              <Command>{INVITE_ADMIN}</Command>
              <p className="text-muted-foreground">{m.setup_step_docker()}</p>
              <Command>{INVITE_ADMIN_DOCKER}</Command>
            </Step>
            <Step number={2}>
              <p>{m.setup_step_open()}</p>
            </Step>
          </ol>
        </CardContent>
      </Card>
      <section className="flex flex-col gap-2 px-1">
        <h2 className="font-semibold">{m.setup_restore_title()}</h2>
        <p className="text-sm text-muted-foreground">{m.setup_restore()}</p>
        <Command>{RESTORE}</Command>
      </section>
    </AuthLayout>
  )
}

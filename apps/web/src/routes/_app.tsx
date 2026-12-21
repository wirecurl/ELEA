import { createFileRoute, Outlet, redirect } from '@tanstack/react-router'

import { isApiError } from '@/lib/api/client'
import { meQuery } from '@/lib/api/endpoints'

/** Everything behind sign-in. Without a session it sends the user to sign-in and back here after. */
export const Route = createFileRoute('/_app')({
  beforeLoad: async ({ context: { queryClient }, location }) => {
    try {
      return { me: await queryClient.ensureQueryData(meQuery) }
    } catch (error) {
      if (isApiError(error, 'unauthenticated')) {
        throw redirect({ to: '/sign-in', search: { redirect: location.href } })
      }
      throw error
    }
  },
  component: Outlet,
})

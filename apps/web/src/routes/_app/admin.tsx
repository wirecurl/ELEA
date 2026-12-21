import { createFileRoute, redirect } from '@tanstack/react-router'

/** Administration is for admins only; anyone else goes back to the library. */
export const Route = createFileRoute('/_app/admin')({
  beforeLoad: ({ context: { me } }) => {
    if (!me.isAdmin) throw redirect({ to: '/' })
  },
})

import { createFileRoute, Outlet, redirect, useNavigate } from '@tanstack/react-router'
import { useEffect } from 'react'

/** Administration is for admins only; anyone else goes back to the library. */
export const Route = createFileRoute('/_app/admin')({
  beforeLoad: ({ context: { me } }) => {
    if (!me.isAdmin) throw redirect({ to: '/' })
  },
  component: Administration,
})

/** Escape leaves administration for the library. */
function Administration() {
  const navigate = useNavigate()

  useEffect(() => {
    const leave = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) return
      if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return
      // Open menus and dialogs stop Escape themselves; a field keeps it, so a slip does not lose what was typed.
      const { target } = event
      if (target instanceof HTMLElement && (target.isContentEditable || target.closest('input, textarea, select'))) {
        return
      }
      void navigate({ to: '/' })
    }
    window.addEventListener('keydown', leave)
    return () => window.removeEventListener('keydown', leave)
  }, [navigate])

  return <Outlet />
}

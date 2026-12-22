import { createFileRoute, redirect } from '@tanstack/react-router'

/** Bookmarks of the former settings page, which held backups, trash, sign-in and integrity, land on its first part. */
export const Route = createFileRoute('/_app/admin/settings')({
  beforeLoad: () => {
    throw redirect({ to: '/admin/backups', replace: true })
  },
})

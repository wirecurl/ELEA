import { createFileRoute } from '@tanstack/react-router'

import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/')({
  component: Home,
})

function Home() {
  return <main className="grid min-h-svh place-content-center">{m.home_empty()}</main>
}

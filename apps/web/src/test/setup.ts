import { cleanup, configure } from '@testing-library/react'
import { toast } from 'sonner'
import { afterEach, beforeEach, vi } from 'vitest'

import { FakeEventSource } from './event-source'

// Routes load their code on first visit, which takes over a second while the whole check runs at once.
configure({ asyncUtilTimeout: 5000 })

// Testing Library only cleans up by itself when Vitest's globals are on.
afterEach(cleanup)

// Toasts live in a module-level store; the next test's Toaster would show the last test's ones again.
afterEach(() => toast.dismiss())

// happy-dom has no EventSource; the signed-in app opens one for live updates.
beforeEach(() => {
  FakeEventSource.opened = []
  vi.stubGlobal('EventSource', FakeEventSource)
})

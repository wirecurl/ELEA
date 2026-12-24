import { cleanup, configure } from '@testing-library/react'
import { toast } from 'sonner'
import { afterAll, afterEach, beforeEach, vi } from 'vitest'

import { takeUnanswered } from './api'
import { FakeEventSource } from './event-source'
import { InlineWorker } from './inline-worker'

// Routes load their code on first visit, which takes seconds while other checks keep the machine busy. The limit only
// ends a test that waits for something that never comes.
configure({ asyncUtilTimeout: 20_000 })

// A request no handler answers only puts its query in an error state, which a test need not look at. Hooks run
// last to first, so this one runs after the others, which still clean up when it fails.
beforeEach(() => void takeUnanswered())
afterEach(() => {
  const unanswered = [...new Set(takeUnanswered())]
  if (unanswered.length > 0) throw new Error(`requests without a handler:\n${unanswered.join('\n')}`)
})

// Testing Library only cleans up by itself when Vitest's globals are on.
afterEach(cleanup)

// Toasts live in a module-level store; the next test's Toaster would show the last test's ones again.
afterEach(() => toast.dismiss())

// A toast that closes leaves 200 ms later, on a timer that nothing clears and that needs the window.
afterAll(async () => {
  if (toast.getHistory().length > 0) await new Promise((resolve) => setTimeout(resolve, 250))
})

// happy-dom has no EventSource; the signed-in app opens one for live updates.
beforeEach(() => {
  FakeEventSource.opened = []
  vi.stubGlobal('EventSource', FakeEventSource)
})

// happy-dom has no workers; the timeline decodes its placeholders in one.
beforeEach(() => vi.stubGlobal('Worker', InlineWorker))

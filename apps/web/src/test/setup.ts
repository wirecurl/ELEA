import { cleanup } from '@testing-library/react'
import { toast } from 'sonner'
import { afterEach } from 'vitest'

// Testing Library only cleans up by itself when Vitest's globals are on.
afterEach(cleanup)

// Toasts live in a module-level store; the next test's Toaster would show the last test's ones again.
afterEach(() => toast.dismiss())

import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { toast } from 'sonner'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { ThemeProvider } from '@/components/theme-provider'

import { Toaster } from './sonner'

afterEach(() => {
  toast.dismiss()
})

describe('the action of a toast', () => {
  it.each(['mouse', 'keyboard'])('gives the focus back at once with the %s, also below another toast', async (by) => {
    const undo = vi.fn()
    render(
      <ThemeProvider>
        <button>viewer</button>
        <Toaster />
      </ThemeProvider>,
    )
    const before = screen.getByRole('button', { name: 'viewer' })
    toast('one', { duration: Infinity })
    toast('two', { duration: Infinity, action: { label: 'Undo', onClick: undo } })
    const action = await screen.findByRole('button', { name: 'Undo' })
    before.focus()

    const user = userEvent.setup()
    if (by === 'mouse') await user.click(action)
    else {
      action.focus()
      await user.keyboard('{Enter}')
    }
    expect(undo).toHaveBeenCalledOnce()
    expect(document.activeElement).toBe(before)
    await waitFor(() => expect(screen.queryByText('two')).toBeNull())
    expect(screen.getByText('one')).toBeTruthy()
    expect(document.activeElement).toBe(before)
  })
})

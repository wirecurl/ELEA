import { act, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, expect, it, vi } from 'vitest'

import { findLevel } from '@/lib/level/level'
import type { Level } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { commandsIn } from '@/test/api'
import { renderApp } from '@/test/app'
import { api, editorEnvironment, openEditor, save } from '@/test/photo-editor'

vi.mock('@/lib/level/level')
vi.mock('@/lib/color/painter', async (load) => ({
  ...(await load<object>()),
  smallPicture: () => new ImageData(4, 3),
}))

const LEVEL: Level = { straighten: -2.5, vertical: 30, horizontal: 4 }

editorEnvironment()
beforeEach(() => {
  vi.mocked(findLevel).mockReset().mockResolvedValue(LEVEL)
})

const straightened = (editor: HTMLElement) =>
  within(editor).getByRole('textbox', { name: m.edit_straighten() }).getAttribute('value')
const levelButton = (editor: HTMLElement) => within(editor).getByRole('button', { name: m.edit_automatic() })

it('straightens and tilts the photo in one step', async () => {
  const calls = api()
  const { user } = renderApp('/photos/a')
  const editor = await openEditor(user)
  await user.click(levelButton(editor))
  await waitFor(() => expect(straightened(editor)).toContain('2.5'))
  await user.keyboard('a')
  expect(await screen.findByText(m.edit_automatic_level())).toBeTruthy()
  await save(user, editor)

  await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
  const { straighten, ...perspective } = LEVEL
  const [command] = commandsIn(calls)
  expect(command).toMatchObject({ edit: { straighten, perspective }, steps: [{ edit: { straighten, perspective } }] })
})

it('says when nothing in the photo tells, and leaves it as it is', async () => {
  api()
  vi.mocked(findLevel).mockResolvedValue(undefined)
  const { user } = renderApp('/photos/a')
  const editor = await openEditor(user)
  await user.click(levelButton(editor))
  expect(await screen.findByText(m.edit_automatic_unclear())).toBeTruthy()
  expect(within(editor).getByRole('button', { name: m.edit_undo() }).getAttribute('aria-disabled')).toBe('true')
})

it('says when the lines could not be looked for, and can be asked again', async () => {
  api()
  vi.mocked(findLevel).mockRejectedValueOnce(new Error('gone'))
  const { user } = renderApp('/photos/a')
  const editor = await openEditor(user)
  await user.click(levelButton(editor))
  expect(await screen.findByText(m.error_unexpected())).toBeTruthy()
  await user.click(levelButton(editor))
  await waitFor(() => expect(straightened(editor)).toContain('2.5'))
})

it('looks again at a photo that was turned meanwhile', async () => {
  api()
  let answer: ((level: Level) => void) | undefined
  vi.mocked(findLevel).mockReturnValueOnce(new Promise((resolve) => (answer = resolve)))
  const { user } = renderApp('/photos/a')
  const editor = await openEditor(user)
  await user.click(levelButton(editor))
  await user.keyboard('r')
  await act(async () => answer?.({ ...LEVEL, straighten: 9 }))
  await waitFor(() => expect(straightened(editor)).toContain('2.5'))
  expect(vi.mocked(findLevel).mock.calls.map(([{ quarterTurns }]) => quarterTurns)).toEqual([0, 1])
})

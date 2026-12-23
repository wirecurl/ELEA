import { m } from '@/paraglide/messages'

/** How far a jump in a video goes, in seconds. */
export const JUMP_SECONDS = 10

/** The speeds a video can be set to. */
export const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2] as const

export type Jump = 'back' | 'forward'

/** The keys of a video; a letter would be taken by what acts on every photo. */
export const PLAYER_KEYS = {
  play: 'Space',
  back: 'Shift+ArrowLeft',
  forward: 'Shift+ArrowRight',
  slower: '<',
  faster: '>',
}

/** What each of {@link PLAYER_KEYS} does, for the overview of the shortcuts. */
export const playerShortcuts = () => ({
  title: m.shortcuts_videos(),
  items: [
    { keys: [PLAYER_KEYS.play], label: m.shortcuts_play() },
    { keys: [PLAYER_KEYS.back, PLAYER_KEYS.forward], label: m.shortcuts_jump({ seconds: JUMP_SECONDS }) },
    { keys: [PLAYER_KEYS.slower, PLAYER_KEYS.faster], label: m.shortcuts_speed() },
  ],
})

/** The next slower or faster of {@link SPEEDS}, also from one that only the browser's own controls offer. */
export const nextSpeed = (speed: number, towards: 'slower' | 'faster'): number =>
  (towards === 'faster' ? SPEEDS.find((one) => one > speed) : SPEEDS.findLast((one) => one < speed)) ?? speed

/** Where a double tap at `x` jumps to in a video as wide as `rect`: back at its left, forward at its right third. */
export function jumpAt(x: number, rect: { left: number; width: number }): Jump | undefined {
  const share = (x - rect.left) / rect.width
  if (share < 1 / 3) return 'back'
  return share > 2 / 3 ? 'forward' : undefined
}

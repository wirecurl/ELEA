import { FastForwardIcon, GaugeIcon, RewindIcon } from 'lucide-react'
import {
  type KeyboardEvent,
  type ReactNode,
  type RefCallback,
  useCallback,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from 'react'

import { MENU_WIDTH, MenuEntries } from '@/components/menu-entries'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import type { SubmenuEntry } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import { isShortcut, writes } from '@/lib/shortcuts'
import { m } from '@/paraglide/messages'

import { type Jump, JUMP_SECONDS, nextSpeed, PLAYER_KEYS, SPEEDS } from './player'
import { GLASS } from './toolbar-button'

/** How long a note about a jump or the speed stays. */
const NOTE_MS = 900
/** How long after a double tap it takes effect. */
const TAP_SETTLES_MS = 100

/** A video of the viewer that can play. */
export interface Player {
  /** Its entry in the menus. */
  entry: SubmenuEntry
  /** The button with its speed. */
  button: ReactNode
  /** What was just done to it. */
  note: string | undefined
  /** Whether it took the key. */
  onKey: (event: KeyboardEvent) => boolean
  onDoubleTap: (jump: Jump) => void
}

const times = (speed: number) => `${formatCount(speed)}×`

function moveTo(video: HTMLVideoElement, seconds: number) {
  video.currentTime = seconds
}

function playAt(video: HTMLVideoElement, speed: number) {
  // Loading the video again would go back to the default.
  video.defaultPlaybackRate = speed
  video.playbackRate = speed
}

/** The video that `ref` is put on, for as long as it is there. Its speed goes with it. */
export function usePlayer(): { ref: RefCallback<HTMLVideoElement>; player: Player | undefined } {
  const [video, setVideo] = useState<HTMLVideoElement | null>(null)
  const [note, setNote] = useState<{ text: string }>()
  const settling = useRef<ReturnType<typeof setTimeout>>(undefined)

  // The browser's own controls may change it as well.
  const subscribe = useCallback(
    (onChange: () => void) => {
      video?.addEventListener('ratechange', onChange)
      return () => video?.removeEventListener('ratechange', onChange)
    },
    [video],
  )
  const speed = useSyncExternalStore(subscribe, () => video?.playbackRate ?? 1)

  useEffect(() => {
    if (!note) return
    const timer = setTimeout(() => setNote(undefined), NOTE_MS)
    return () => clearTimeout(timer)
  }, [note])
  useEffect(
    () => () => {
      clearTimeout(settling.current)
      setNote(undefined)
    },
    [video],
  )

  if (!video) return { ref: setVideo, player: undefined }

  const labels = {
    back: m.video_back({ seconds: JUMP_SECONDS }),
    forward: m.video_forward({ seconds: JUMP_SECONDS }),
  }
  const target = (jump: Jump) => video.currentTime + (jump === 'back' ? -JUMP_SECONDS : JUMP_SECONDS)
  const jump = (towards: Jump) => {
    moveTo(video, target(towards))
    setNote({ text: labels[towards] })
  }
  const setSpeed = (next: number) => {
    playAt(video, next)
    setNote({ text: times(next) })
  }

  const entry: SubmenuEntry = {
    key: 'playback',
    label: m.video_playback(),
    icon: GaugeIcon,
    groups: [
      {
        title: m.video_speed(),
        entries: SPEEDS.map((one) => ({
          key: String(one),
          label: times(one),
          chosen: one === speed,
          choose: () => setSpeed(one),
        })),
      },
      [
        {
          key: 'back',
          label: labels.back,
          icon: RewindIcon,
          shortcut: PLAYER_KEYS.back,
          run: () => jump('back'),
        },
        {
          key: 'forward',
          label: labels.forward,
          icon: FastForwardIcon,
          shortcut: PLAYER_KEYS.forward,
          run: () => jump('forward'),
        },
      ],
    ],
  }

  return {
    ref: setVideo,
    player: {
      entry,
      button: (
        <DropdownMenu>
          <DropdownMenuTrigger
            render={
              <Button
                variant="ghost"
                size="sm"
                aria-label={m.video_speed_now({ speed: times(speed) })}
                className={`${GLASS} h-10 rounded-full px-3 font-semibold tabular-nums`}
              />
            }
          >
            <GaugeIcon aria-hidden />
            {times(speed)}
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" className={MENU_WIDTH}>
            <MenuEntries kind="dropdown" groups={entry.groups} />
          </DropdownMenuContent>
        </DropdownMenu>
      ),
      note: note?.text,
      onKey: (event) => {
        if (isShortcut(event, PLAYER_KEYS.back)) jump('back')
        else if (isShortcut(event, PLAYER_KEYS.forward)) jump('forward')
        else if (writes(event, PLAYER_KEYS.slower)) setSpeed(nextSpeed(video.playbackRate, 'slower'))
        else if (writes(event, PLAYER_KEYS.faster)) setSpeed(nextSpeed(video.playbackRate, 'faster'))
        // Space presses a focused button, and a focused video takes it by itself.
        else if (event.key === ' ' && !(event.target instanceof Element && event.target.closest('button, a, video'))) {
          if (video.paused) void video.play().catch(() => undefined)
          else video.pause()
        } else return false
        return true
      },
      onDoubleTap: (towards) => {
        // Chrome on Android jumps on a double tap by itself, right after this. Set to one place afterwards, the video
        // has not jumped twice.
        const to = target(towards)
        clearTimeout(settling.current)
        settling.current = setTimeout(() => moveTo(video, to), TAP_SETTLES_MS)
        setNote({ text: labels[towards] })
      },
    },
  }
}

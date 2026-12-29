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

/** Which version of a video the viewer plays. */
export interface Quality {
  /** Whether the user chose the original over the light version. */
  original: boolean
  /** Where the version chosen now goes on, with the picture of the other one until then. */
  resume?: { at: number; picture?: string }
  /** The browser decodes an original for which the light version stands in. */
  offerOriginal: () => void
  /** The original does not play after all. */
  refuseOriginal: () => void
}

/** A video of the viewer that can play. */
export interface Player {
  /** Its entry in the menus. */
  entry: SubmenuEntry
  /** The button with its speed. */
  button: ReactNode
  pause: () => void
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

/** The picture a video shows now, no larger than it is shown. */
function pictureOf(video: HTMLVideoElement): string | undefined {
  const scale = Math.min(1, (video.clientWidth * devicePixelRatio) / video.videoWidth)
  const canvas = document.createElement('canvas')
  canvas.width = video.videoWidth * scale
  canvas.height = video.videoHeight * scale
  if (!(canvas.width && canvas.height)) return undefined
  canvas.getContext('2d')?.drawImage(video, 0, 0, canvas.width, canvas.height)
  return canvas.toDataURL('image/jpeg')
}

/**
 * The video that `ref` is put on, for as long as it is there. Its speed goes with it; whether what is `played`, an asset
 * or the part of one, plays from the original is kept until the viewer closes.
 */
export function usePlayer(played: string): {
  ref: RefCallback<HTMLVideoElement>
  player: Player | undefined
  quality: Quality
} {
  const [video, setVideo] = useState<HTMLVideoElement | null>(null)
  // The assets with an original to choose, and whether it is chosen.
  const [originals, setOriginals] = useState<ReadonlyMap<string, boolean>>(new Map())
  const [resume, setResume] = useState<{ played: string } & NonNullable<Quality['resume']>>()
  if (resume && resume.played !== played) setResume(undefined)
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

  const original = originals.get(played)
  const setOriginal = (next: boolean) => setOriginals((current) => new Map(current).set(played, next))
  const quality: Quality = {
    original: original ?? false,
    resume,
    offerOriginal: () => setOriginal(false),
    refuseOriginal: () => setOriginals((current) => new Map([...current].filter(([id]) => id !== played))),
  }
  if (!video) return { ref: setVideo, player: undefined, quality }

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

  const playOriginal = (next: boolean) => {
    if (next === original) return
    setResume({ played, at: video.currentTime, picture: pictureOf(video) })
    setOriginal(next)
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
      {
        title: m.video_quality(),
        entries:
          original === undefined
            ? []
            : [
                {
                  key: 'light',
                  label: m.video_quality_light(),
                  chosen: !original,
                  choose: () => playOriginal(false),
                },
                {
                  key: 'original',
                  label: m.video_quality_original(),
                  chosen: original,
                  choose: () => playOriginal(true),
                },
              ],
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
    quality,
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
      pause: () => video.pause(),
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

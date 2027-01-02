import { useEffect, useRef } from 'react'

/** How the tiles lie, and where what is chosen among them has its place. */
export const LAYOUTS = {
  /** A strip where there is little room, with a place below it for what is chosen, so that the photo above stays put. */
  panel: {
    grid: 'flex flex-col gap-3 p-1 max-lg:min-h-57 lg:grid lg:grid-cols-3 lg:gap-x-2.5',
    tiles:
      'gap-2.5 max-lg:-m-1 max-lg:auto-cols-[5rem] max-lg:grid-flow-col max-lg:overflow-x-auto max-lg:p-1 max-lg:pb-3 lg:contents',
    chosen: 'lg:order-(--after-3) lg:col-span-full',
  },
  dialog: {
    grid: 'grid grid-cols-3 gap-x-2.5 gap-y-3 p-1 sm:grid-cols-5',
    tiles: 'contents',
    chosen: 'order-(--after-3) col-span-full sm:order-(--after-5)',
  },
} as const

/** The place of the last tile in the row of the one at `index`. What has the same place but comes later follows it. */
export const endOfRow = (index: number, columns: number) => (Math.floor(index / columns) + 1) * columns - 1

/** Brings the chosen tile into view when other ones are shown, and its strength once another one is chosen. */
export function useTilesInView(shown: string, chosen: string | undefined) {
  const strip = useRef<HTMLDivElement>(null)
  useEffect(() => {
    strip.current?.querySelector('[data-checked]')?.scrollIntoView({ block: 'nearest', inline: 'center' })
  }, [shown])
  // Below a tile at the bottom its strength would be out of sight.
  const strength = useRef<HTMLDivElement>(null)
  useEffect(() => {
    strength.current?.scrollIntoView({ block: 'nearest' })
  }, [chosen])
  return { strip, strength }
}

import type { Command, Pin } from '@/lib/api/schema.gen'

export type PinCommand = Extract<Command, { type: 'pin' | 'unpin' | 'movePin' }>

/** What a pin is of, as one text to compare and list it by. */
export function pinKey(pin: Pin): string {
  switch (pin.kind) {
    case 'favourites':
    case 'places':
      return pin.kind
    case 'collection':
      return `collection ${pin.collection}`
    case 'album':
      return `album ${pin.albumId}`
    case 'person':
      return `person ${pin.personId}`
    case 'trip':
      return `trip ${pin.tripId}`
    case 'place':
      return `place ${pin.placeId}`
  }
}

const isSame = (one: Pin) => (other: Pin) => pinKey(one) === pinKey(other)

export const isPinned = (pins: readonly Pin[], pin: Pin): boolean => pins.some(isSame(pin))

export const isPinCommand = (command: Command): command is PinCommand =>
  command.type === 'pin' || command.type === 'unpin' || command.type === 'movePin'

/** The pins after a command, by the rules of the server. */
export function pinsAfter(pins: readonly Pin[], command: PinCommand): Pin[] {
  const { pin } = command
  const others = pins.filter((other) => !isSame(pin)(other))
  const pinned = others.length < pins.length
  switch (command.type) {
    case 'pin':
      return pinned ? [...pins] : [...pins, pin]
    case 'unpin':
      return others
    case 'movePin': {
      const { before } = command
      if (!pinned || (before != null && isSame(pin)(before))) return [...pins]
      const at = before == null ? -1 : others.findIndex(isSame(before))
      return at < 0 ? [...others, pin] : [...others.slice(0, at), pin, ...others.slice(at)]
    }
  }
}

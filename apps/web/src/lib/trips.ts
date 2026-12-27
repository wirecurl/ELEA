import type { Destination, Trip } from '@/lib/api/schema.gen'
import { formatCountry, formatDayRange, formatList } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

/** Where most of a trip was, such as "Nice" or "Austria and Italy", in the interface language. */
function destinationName(destination: Destination): string {
  if (destination.kind === 'countries') return formatList(destination.countryCodes.map((code) => formatCountry(code)))
  return (getLocale() === 'de' && destination.de) || destination.name
}

/** What the user called a trip, else where it went. */
export const tripName = ({ name, destination }: Trip): string =>
  name ?? (destination ? destinationName(destination) : m.trip())

/** The days of a trip, such as "May 15 – 17, 2024". */
export function tripDays({ parts }: Trip): string {
  const times = parts.flatMap(({ from, to }) => [from, to]).sort()
  const [first = '', last = ''] = [times.at(0), times.at(-1)]
  return formatDayRange(first.slice(0, 10), last.slice(0, 10))
}

/** The id of a trip in an address, which the server takes in this form only. */
export const tripIdOf = (text: string): string | undefined =>
  /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(text) ? text : undefined

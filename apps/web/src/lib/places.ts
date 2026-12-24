import type { PlaceSummary } from '@/lib/api/schema.gen'
import { formatCity, formatCountry, formatPlace } from '@/lib/format'
import { getLocale, locales } from '@/paraglide/runtime'

interface Country {
  code: string
  name: string
  places: PlaceSummary[]
}

/** The place with the most first, those with as many by the name they are shown with. */
function inOrder(places: readonly PlaceSummary[]): PlaceSummary[] {
  const collator = new Intl.Collator(getLocale())
  return [...places].sort(
    (a, b) => b.assetCount - a.assetCount || collator.compare(formatCity(a.place), formatCity(b.place)),
  )
}

/** The places by country, the countries by name. */
export function byCountry(places: readonly PlaceSummary[]): Country[] {
  const countries = new Map<string, Country>()
  for (const summary of inOrder(places)) {
    const code = summary.place.countryCode
    const country = countries.get(code) ?? { code, name: formatCountry(code), places: [] }
    country.places.push(summary)
    countries.set(code, country)
  }
  const collator = new Intl.Collator(getLocale())
  return [...countries.values()].sort((a, b) => collator.compare(a.name, b.name))
}

/** The places to choose from, each found by its names in every language. */
export const placeOptions = (places: readonly PlaceSummary[]) =>
  inOrder(places).map(({ place }) => ({
    value: place.id,
    label: formatPlace(place),
    foundBy: locales.map((locale) => formatPlace(place, locale)).join('\n'),
  }))

export type PlaceOption = ReturnType<typeof placeOptions>[number]

import type { PlaceSummary } from '@/lib/api/schema.gen'
import { formatCountry } from '@/lib/format'
import { getLocale } from '@/paraglide/runtime'

interface Country {
  code: string
  name: string
  places: PlaceSummary[]
}

/** The places by country, the countries by name; each keeps the server's order, the place with the most first. */
export function byCountry(places: readonly PlaceSummary[]): Country[] {
  const countries = new Map<string, Country>()
  for (const summary of places) {
    const code = summary.place.countryCode
    const country = countries.get(code) ?? { code, name: formatCountry(code), places: [] }
    country.places.push(summary)
    countries.set(code, country)
  }
  const collator = new Intl.Collator(getLocale())
  return [...countries.values()].sort((a, b) => collator.compare(a.name, b.name))
}

import { InfoIcon } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from '@/components/ui/popover'
import { m } from '@/paraglide/messages'

const LINK = 'underline underline-offset-2 hover:text-foreground'

/**
 * Whose map it is, small in its corner, and all about it once asked. OpenStreetMap wants its name to be seen without
 * asking.
 */
export function MapCredit() {
  return (
    <Popover>
      <PopoverTrigger
        render={
          <Button
            variant="secondary"
            size="xs"
            className="absolute right-2 bottom-2 font-normal shadow-sm after:absolute after:-inset-2"
          />
        }
      >
        © OpenStreetMap
        <InfoIcon data-icon="inline-end" />
        <span className="sr-only">{m.places_map_about()}</span>
      </PopoverTrigger>
      <PopoverContent side="top" align="end" className="w-fit max-w-[calc(100vw-1rem)] gap-2">
        <PopoverTitle>{m.places_map_about()}</PopoverTitle>
        <p className="text-muted-foreground">
          <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noreferrer" className={LINK}>
            {m.places_map_osm()}
          </a>
        </p>
        <p className="text-muted-foreground">
          {m.places_attribution()}{' '}
          <a href="https://www.geonames.org/" target="_blank" rel="noreferrer" className={LINK}>
            GeoNames
          </a>
          {', '}
          <a href="https://creativecommons.org/licenses/by/4.0/" target="_blank" rel="noreferrer" className={LINK}>
            CC BY 4.0
          </a>
        </p>
      </PopoverContent>
    </Popover>
  )
}

import { cn } from 'cn'
import { InfoIcon } from 'lucide-react'

import { IconButton } from '@/components/icon-button'
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from '@/components/ui/popover'
import { m } from '@/paraglide/messages'

const NAMES = '© OpenMapTiles © OpenStreetMap'
const LINK = 'underline underline-offset-2 hover:text-foreground'

/**
 * Whose map it is, small in its corner, and all about it once asked. OpenMapTiles and OpenStreetMap want their names to
 * be seen without asking until the user moves the map; `folded`, only the icon stays.
 */
export function MapCredit({ folded }: { folded: boolean }) {
  return (
    <Popover>
      <PopoverTrigger
        render={
          <IconButton
            variant="secondary"
            size="xs"
            label={`${NAMES} ${m.places_map_about()}`}
            hint={m.places_map_about()}
            side="left"
            data-folded={folded || undefined}
            className="absolute right-2 bottom-2 h-auto min-h-6 max-w-[calc(100%-1rem)] gap-0 pr-1.25 pl-2.5 text-left font-normal whitespace-normal shadow-sm after:absolute after:-inset-2 data-folded:h-6 data-folded:pl-1.25"
          />
        }
      >
        <span
          className={cn(
            'grid grid-cols-[1fr] transition-[grid-template-columns,opacity] duration-(--duration-spring)',
            folded && 'grid-cols-[0fr] opacity-0',
          )}
        >
          <span className="min-w-0 overflow-hidden">
            <span className={cn('pr-1', folded && 'whitespace-nowrap')}>{NAMES}</span>
          </span>
        </span>
        <InfoIcon />
      </PopoverTrigger>
      <PopoverContent side="top" align="end" className="w-fit max-w-[calc(100vw-1rem)] gap-2">
        <PopoverTitle>{m.places_map_about()}</PopoverTitle>
        <p className="text-muted-foreground">
          <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noreferrer" className={LINK}>
            {m.places_map_osm()}
          </a>
        </p>
        <p className="text-muted-foreground">
          <a href="https://openmaptiles.org/" target="_blank" rel="noreferrer" className={LINK}>
            © OpenMapTiles
          </a>
        </p>
        <p className="text-muted-foreground">
          {m.places_map_provided()}{' '}
          <a href="https://openfreemap.org/" target="_blank" rel="noreferrer" className={LINK}>
            OpenFreeMap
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

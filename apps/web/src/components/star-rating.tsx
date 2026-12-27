import { cn } from 'cn'
import { StarIcon } from 'lucide-react'

import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { m } from '@/paraglide/messages'

const STARS = [1, 2, 3, 4, 5]

/** So many stars, to look at. */
export function Stars({ rating }: { rating: number }) {
  return (
    <span role="img" aria-label={m.rating_stars({ count: rating })} className="flex h-5 items-center gap-0.5">
      {STARS.slice(0, rating).map((star) => (
        <StarIcon key={star} aria-hidden className="size-3.5 fill-current" />
      ))}
    </span>
  )
}

/** Chooses one to five stars. Pressing the chosen one again takes them away. */
export function StarPicker({
  label,
  rating,
  onChange,
}: {
  label: string
  rating: number | undefined
  onChange: (rating: number | undefined) => void
}) {
  return (
    <ToggleGroup
      aria-label={label}
      size="sm"
      spacing={0}
      value={rating === undefined ? [] : [String(rating)]}
      onValueChange={([next]: unknown[]) => onChange(STARS.find((star) => String(star) === next))}
    >
      {STARS.map((star) => (
        <ToggleGroupItem
          key={star}
          value={String(star)}
          aria-label={m.rating_stars({ count: star })}
          // The stars up to the chosen one say it, not a ground behind that one.
          className="group-data-[spacing=0]/toggle-group:rounded-3xl group-data-[spacing=0]/toggle-group:px-1.5 aria-pressed:bg-transparent"
        >
          <StarIcon className={cn(rating !== undefined && star <= rating ? 'fill-current' : 'text-muted-foreground')} />
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  )
}

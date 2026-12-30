import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'

/** Whether a mask is left in a range or in everything but that. */
export function RangeSide({
  label,
  only,
  but,
  inverted = false,
  onChange,
}: {
  label: string
  only: string
  but: string
  inverted: boolean | undefined
  onChange: (inverted: boolean) => void
}) {
  return (
    <ToggleGroup
      aria-label={label}
      variant="outline"
      size="sm"
      value={[inverted ? 'but' : 'only']}
      onValueChange={([side]) => side && onChange(side === 'but')}
    >
      <ToggleGroupItem value="only">{only}</ToggleGroupItem>
      <ToggleGroupItem value="but">{but}</ToggleGroupItem>
    </ToggleGroup>
  )
}

import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'

const MATCHES = ['all', 'any'] as const
type Match = (typeof MATCHES)[number]

/** Whether all of several things chosen have to be there or any of them. */
export function MatchToggle({
  label,
  names,
  match,
  onChange,
}: {
  label: string
  names: Record<Match, string>
  match: Match
  onChange: (match: Match) => void
}) {
  return (
    <ToggleGroup
      aria-label={label}
      variant="outline"
      size="sm"
      spacing={0}
      value={[match]}
      onValueChange={([next]: unknown[]) => {
        // Pressing the chosen one again would leave none chosen; it stays.
        const chosen = MATCHES.find((value) => value === next)
        if (chosen) onChange(chosen)
      }}
    >
      {MATCHES.map((value) => (
        <ToggleGroupItem key={value} value={value}>
          {names[value]}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  )
}

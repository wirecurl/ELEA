import { useQuery } from '@tanstack/react-query'
import { CircleCheckIcon, FileWarningIcon, TriangleAlertIcon } from 'lucide-react'

import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Card, CardContent } from '@/components/ui/card'
import { Item, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Skeleton } from '@/components/ui/skeleton'
import { integrityQuery } from '@/lib/api/endpoints'
import type { Integrity, IntegrityProblem, OriginalProblem } from '@/lib/api/schema.gen'
import { formatBytes, formatCount, formatDateTime } from '@/lib/format'
import { m } from '@/paraglide/messages'

/** A dying disk can report thousands; the first ones are enough to act on. */
const LISTED = 100

const PROBLEMS: Record<OriginalProblem, () => string> = {
  missing: m.integrity_problem_missing,
  wrongSize: m.integrity_problem_wrong_size,
  wrongHash: m.integrity_problem_wrong_hash,
  unreadable: m.integrity_problem_unreadable,
}

/** What the nightly scrub found when it last read each original. */
export function IntegritySection() {
  const integrity = useQuery(integrityQuery)
  return (
    <Section title={m.integrity_title()} description={m.integrity_description()}>
      {integrity.isPending ? (
        <Skeleton className="h-24" />
      ) : integrity.isError ? (
        <LoadError error={integrity.error} onRetry={() => void integrity.refetch()} />
      ) : integrity.data.problems.length === 0 ? (
        <Intact integrity={integrity.data} />
      ) : (
        <Problems integrity={integrity.data} />
      )}
    </Section>
  )
}

function Progress({ integrity }: { integrity: Integrity }) {
  return (
    <>
      {integrity.lastCheckedAt
        ? m.integrity_last_checked({ date: formatDateTime(integrity.lastCheckedAt) })
        : m.integrity_never_checked()}
      <br />
      {m.integrity_progress({ checked: formatCount(integrity.checked), originals: formatCount(integrity.originals) })}
    </>
  )
}

function Intact({ integrity }: { integrity: Integrity }) {
  return (
    <Card>
      <CardContent>
        <Item className="p-0">
          <ItemMedia variant="icon" className="text-primary">
            <CircleCheckIcon />
          </ItemMedia>
          <ItemContent>
            <ItemTitle>{m.integrity_ok()}</ItemTitle>
            <ItemDescription className="line-clamp-none">
              <Progress integrity={integrity} />
            </ItemDescription>
          </ItemContent>
        </Item>
      </CardContent>
    </Card>
  )
}

function Problems({ integrity }: { integrity: Integrity }) {
  const count = integrity.problems.length
  const hidden = count - LISTED
  return (
    <>
      <Alert variant="destructive">
        <TriangleAlertIcon />
        <AlertTitle>{m.integrity_problems({ count, shown: formatCount(count) })}</AlertTitle>
        <AlertDescription>
          <p>{m.integrity_problems_hint()}</p>
          <p>
            <Progress integrity={integrity} />
          </p>
        </AlertDescription>
      </Alert>
      <ItemGroup aria-label={m.integrity_problems({ count, shown: formatCount(count) })}>
        {integrity.problems.slice(0, LISTED).map((problem) => (
          <ProblemItem key={problem.sha256} problem={problem} />
        ))}
      </ItemGroup>
      {hidden > 0 && (
        <p className="text-sm text-muted-foreground">
          {m.integrity_more({ count: hidden, shown: formatCount(hidden) })}
        </p>
      )}
    </>
  )
}

function ProblemItem({ problem }: { problem: IntegrityProblem }) {
  return (
    <Item role="listitem" variant="outline" size="sm">
      <ItemMedia variant="icon">
        <FileWarningIcon />
      </ItemMedia>
      <ItemContent className="min-w-0">
        <ItemTitle className="flex-wrap">
          <Badge variant="destructive">{PROBLEMS[problem.problem]()}</Badge>
          <span className="text-muted-foreground">{formatBytes(problem.size)}</span>
        </ItemTitle>
        <code className="font-mono text-xs break-all">{problem.sha256}</code>
        <ItemDescription className="line-clamp-none">
          {m.integrity_found({ date: formatDateTime(problem.checkedAt) })}
          <br />
          {problem.verifiedAt
            ? m.integrity_intact_last({ date: formatDateTime(problem.verifiedAt) })
            : m.integrity_never_intact()}
        </ItemDescription>
      </ItemContent>
    </Item>
  )
}

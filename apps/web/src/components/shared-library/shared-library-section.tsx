import { useQuery, useQueryClient } from '@tanstack/react-query'
import { LogOutIcon, MailIcon, PencilIcon, UserIcon, UsersIcon } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'

import { IconButton } from '@/components/icon-button'
import { LoadError } from '@/components/load-error'
import { NameDialog } from '@/components/name-dialog'
import { Section } from '@/components/section'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Item, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Skeleton } from '@/components/ui/skeleton'
import {
  createSharedLibrary,
  librariesQuery,
  libraryInvitationsQuery,
  meQuery,
  renameSharedLibrary,
} from '@/lib/api/endpoints'
import type { Library, Me, SharedLibraryInvitation } from '@/lib/api/schema.gen'
import { formatDate } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

import { ContributionRules } from './contribution-rules'
import { InviteMember } from './invite-member'
import { LeaveDialog } from './leave-dialog'
import { ReceivedInvitations } from './received-invitations'

/** The shared library as the user sees it: to create or join it, or, as a member, to run it. */
export function SharedLibrarySection() {
  const me = useQuery(meQuery)
  const libraries = useQuery(librariesQuery)
  const invitations = useQuery(libraryInvitationsQuery)
  const shared = libraries.data?.find((library) => library.kind === 'shared')

  const failed = [me, libraries, invitations].find((query) => query.isError)
  const body = failed ? (
    <LoadError error={failed.error} onRetry={() => void failed.refetch()} />
  ) : !me.data || !libraries.data || !invitations.data ? (
    <Skeleton className="h-32" />
  ) : shared ? (
    <Membership me={me.data} library={shared} invitations={invitations.data} />
  ) : (
    <Outside me={me.data} invitations={invitations.data} />
  )

  return (
    <>
      <Section title={m.shared_title()} description={m.shared_description()}>
        {body}
      </Section>
      {shared && <ContributionRules />}
    </>
  )
}

function Outside({ me, invitations }: { me: Me; invitations: readonly SharedLibraryInvitation[] }) {
  const queryClient = useQueryClient()
  const [creating, setCreating] = useState(false)
  const received = invitations.filter((invitation) => invitation.user.id === me.id)
  if (received.length > 0) return <ReceivedInvitations invitations={received} />
  return (
    <Empty className="border border-dashed">
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <UsersIcon />
        </EmptyMedia>
        <EmptyTitle>{m.shared_none_title()}</EmptyTitle>
        <EmptyDescription>{m.shared_none_description()}</EmptyDescription>
      </EmptyHeader>
      <EmptyContent>
        <Button onClick={() => setCreating(true)}>{m.shared_create()}</Button>
      </EmptyContent>
      <NameDialog
        open={creating}
        onOpenChange={setCreating}
        title={m.shared_create()}
        submit={m.shared_create_submit()}
        onSubmit={async (name) => {
          try {
            await createSharedLibrary(name)
          } catch (error) {
            toastError(error)
            throw error
          }
          toast.success(m.shared_created({ name }))
          await queryClient.invalidateQueries({ queryKey: librariesQuery.queryKey })
        }}
      />
    </Empty>
  )
}

function Membership({
  me,
  library,
  invitations,
}: {
  me: Me
  library: Library
  invitations: readonly SharedLibraryInvitation[]
}) {
  const queryClient = useQueryClient()
  const [renaming, setRenaming] = useState(false)
  const [leaving, setLeaving] = useState(false)
  const name = library.name ?? m.library_shared()
  const pending = invitations.filter((invitation) => invitation.user.id !== me.id)
  const excluded = new Set([
    ...library.members.map((member) => member.id),
    ...pending.map((invitation) => invitation.user.id),
  ])

  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-wrap items-center gap-x-2 gap-y-2">
        <div className="flex min-w-0 flex-1 flex-col">
          <h3 className="truncate text-lg font-semibold">{name}</h3>
          <p className="text-sm text-muted-foreground">
            {m.shared_member_count({ count: library.members.length, shown: String(library.members.length) })}
          </p>
        </div>
        <IconButton label={m.shared_rename()} onClick={() => setRenaming(true)}>
          <PencilIcon />
        </IconButton>
        <Button variant="destructive" size="sm" onClick={() => setLeaving(true)}>
          <LogOutIcon data-icon="inline-start" />
          {library.members.length === 1 ? m.shared_dissolve() : m.shared_leave()}
        </Button>
      </div>
      <ItemGroup aria-label={m.shared_members()}>
        {library.members.map((member) => (
          <Item key={member.id} role="listitem" variant="outline" size="sm">
            <ItemMedia variant="icon">
              <UserIcon />
            </ItemMedia>
            <ItemContent>
              <ItemTitle>
                {member.name}
                {member.id === me.id && <Badge variant="secondary">{m.shared_you()}</Badge>}
              </ItemTitle>
            </ItemContent>
          </Item>
        ))}
        {pending.map((invitation) => (
          <Item key={invitation.id} role="listitem" variant="outline" size="sm">
            <ItemMedia variant="icon">
              <MailIcon />
            </ItemMedia>
            <ItemContent>
              <ItemTitle>
                {invitation.user.name}
                <Badge variant="outline">{m.shared_invited()}</Badge>
              </ItemTitle>
              <ItemDescription>
                {m.shared_invited_by({ name: invitation.invitedBy.name, date: formatDate(invitation.createdAt) })}
              </ItemDescription>
            </ItemContent>
          </Item>
        ))}
      </ItemGroup>
      <InviteMember excluded={excluded} />
      <NameDialog
        open={renaming}
        onOpenChange={setRenaming}
        title={m.shared_rename_title()}
        submit={m.shared_rename()}
        initial={library.name ?? ''}
        onSubmit={async (next) => {
          if (next === library.name) return
          try {
            await renameSharedLibrary(next)
          } catch (error) {
            toastError(error)
            throw error
          }
          await queryClient.invalidateQueries({ queryKey: librariesQuery.queryKey })
        }}
      />
      <LeaveDialog open={leaving} onOpenChange={setLeaving} name={name} last={library.members.length === 1} />
    </div>
  )
}

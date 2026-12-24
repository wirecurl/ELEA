import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { ChevronDownIcon, PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react'
import { useRef, useState } from 'react'
import { toast } from 'sonner'

import { type Confirmation, ConfirmDialog } from '@/components/confirm-dialog'
import { EntryContextMenu, EntryMenu } from '@/components/entry-menus'
import { IconButton } from '@/components/icon-button'
import { LoadError } from '@/components/load-error'
import { NameDialog } from '@/components/name-dialog'
import { Section } from '@/components/section'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { Empty, EmptyContent, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { deletePresets, movePresets, presetsQuery, renamePreset } from '@/lib/api/endpoints'
import type { Preset, PresetRename } from '@/lib/api/schema.gen'
import type { EntryGroups } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import { importFiles, PRESET_FILES } from '@/lib/preset-import'
import { groupsOf, notesOf, presetsIn } from '@/lib/presets'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

import { ImportResultDialog } from './import-result-dialog'
import { PresetDialog } from './preset-dialog'

const idsOf = (presets: readonly Preset[]) => presets.map(({ id }) => id)

/** The user's presets by group: importing, renaming, sorting and deleting them. */
export function PresetsSection() {
  const queryClient = useQueryClient()
  const query = useQuery(presetsQuery)
  const presets = query.data ?? []
  const groups = groupsOf(presets)
  const refresh = () => queryClient.invalidateQueries({ queryKey: presetsQuery.queryKey })

  const presetImport = usePresetImport(refresh)
  const [editing, setEditing] = useState<{ open: boolean; preset?: Preset }>({ open: false })
  const [renaming, setRenaming] = useState<{ open: boolean; group: string }>({ open: false, group: '' })
  const [deleting, setDeleting] = useState<{ open: boolean; ids: string[]; confirmation?: Confirmation }>({
    open: false,
    ids: [],
  })
  const rename = useMutation({
    mutationFn: ({ id, change }: { id: string; change: PresetRename }) => renamePreset(id, change),
    onSuccess: () => setEditing((current) => ({ ...current, open: false })),
    onError: toastError,
    onSettled: refresh,
  })
  const move = useMutation({ mutationFn: movePresets, onError: toastError, onSettled: refresh })
  const remove = useMutation({
    mutationFn: deletePresets,
    onSuccess: () => {
      setDeleting((current) => ({ ...current, open: false }))
      toast.success(m.presets_deleted())
    },
    onError: toastError,
    onSettled: refresh,
  })

  const askDelete = (preset: Preset) =>
    setDeleting({
      open: true,
      ids: [preset.id],
      confirmation: {
        title: m.presets_delete_title({ name: preset.name }),
        description: m.presets_delete_text(),
        confirm: m.presets_delete_confirm(),
        destructive: true,
      },
    })
  const askDeleteGroup = (name: string, members: readonly Preset[]) =>
    setDeleting({
      open: true,
      ids: idsOf(members),
      confirmation: {
        title: m.presets_delete_group_title({ name }),
        description: m.presets_delete_group_text({ count: members.length, shown: formatCount(members.length) }),
        confirm: m.presets_delete_confirm(),
        destructive: true,
      },
    })
  const list = (members: readonly Preset[]) => (
    <PresetList presets={members} onEdit={(preset) => setEditing({ open: true, preset })} onDelete={askDelete} />
  )
  const ungrouped = presetsIn(presets, undefined)

  return (
    <Section
      title={m.presets_title()}
      description={m.presets_description()}
      action={
        <div className="flex items-center gap-2">
          {presetImport.progress !== undefined && (
            <span className="text-sm text-muted-foreground">{presetImport.progress}</span>
          )}
          <IconButton label={m.presets_import()} disabled={presetImport.pending} onClick={presetImport.pick}>
            {presetImport.pending ? <Spinner /> : <PlusIcon />}
          </IconButton>
        </div>
      }
    >
      {query.isError ? (
        <LoadError error={query.error} onRetry={() => void query.refetch()} />
      ) : query.isPending ? (
        <Skeleton role="status" aria-label={m.ui_loading()} className="h-20" />
      ) : presets.length === 0 ? (
        <Empty className="border border-dashed p-6">
          <EmptyHeader>
            <EmptyTitle className="text-sm font-normal text-muted-foreground">{m.presets_empty()}</EmptyTitle>
          </EmptyHeader>
          <EmptyContent>
            <Button disabled={presetImport.pending} onClick={presetImport.pick}>
              {m.presets_import()}
            </Button>
          </EmptyContent>
        </Empty>
      ) : (
        <Card>
          <CardContent className="flex flex-col gap-1">
            {groups.map((group) => {
              const members = presetsIn(presets, group)
              return (
                <Group
                  key={group}
                  name={group}
                  count={members.length}
                  list={() => list(members)}
                  menu={[
                    [
                      {
                        key: 'rename',
                        label: m.presets_group_rename(),
                        icon: PencilIcon,
                        run: () => setRenaming({ open: true, group }),
                      },
                    ],
                    [
                      {
                        key: 'delete',
                        label: m.presets_group_delete(),
                        icon: Trash2Icon,
                        destructive: true,
                        run: () => askDeleteGroup(group, members),
                      },
                    ],
                  ]}
                />
              )
            })}
            {groups.length === 0
              ? list(ungrouped)
              : ungrouped.length > 0 && (
                  <Group name={m.presets_ungrouped()} count={ungrouped.length} list={() => list(ungrouped)} />
                )}
          </CardContent>
        </Card>
      )}
      <PresetDialog
        open={editing.open}
        onOpenChange={(open) => setEditing((current) => ({ ...current, open }))}
        preset={editing.preset}
        groups={groups}
        pending={rename.isPending}
        onSubmit={(id, change) => rename.mutate({ id, change })}
      />
      <NameDialog
        open={renaming.open}
        onOpenChange={(open) => setRenaming((current) => ({ ...current, open }))}
        title={m.presets_group_rename_title()}
        submit={m.ui_save()}
        initial={renaming.group}
        onSubmit={async (group) => {
          await move.mutateAsync({ presetIds: idsOf(presetsIn(presets, renaming.group)), group })
        }}
      />
      <ConfirmDialog
        open={deleting.open}
        onOpenChange={(open) => setDeleting((current) => ({ ...current, open }))}
        pending={remove.isPending}
        onConfirm={() => remove.mutate(deleting.ids)}
        confirmation={deleting.confirmation}
      />
      {presetImport.elements}
    </Section>
  )
}

function Group({
  name,
  count,
  list,
  menu = [],
}: {
  name: string
  count: number
  /** Its presets, made once it is opened. */
  list: () => React.ReactNode
  menu?: EntryGroups
}) {
  return (
    <Collapsible>
      <EntryContextMenu groups={menu} render={<div className="flex items-center gap-1" />}>
        <CollapsibleTrigger
          render={<Button variant="ghost" className="group min-w-0 flex-1 justify-start gap-2 px-2" />}
        >
          <ChevronDownIcon className="-rotate-90 transition-transform group-data-panel-open:rotate-0 motion-reduce:transition-none" />
          <span className="truncate">{name}</span>
          <span className="font-normal text-muted-foreground">
            {m.presets_count({ count, shown: formatCount(count) })}
          </span>
        </CollapsibleTrigger>
        {menu.length > 0 && <EntryMenu label={m.presets_group_menu({ name })} groups={menu} />}
      </EntryContextMenu>
      <CollapsibleContent className="pl-8">{list()}</CollapsibleContent>
    </Collapsible>
  )
}

function PresetList({
  presets,
  onEdit,
  onDelete,
}: {
  presets: readonly Preset[]
  onEdit: (preset: Preset) => void
  onDelete: (preset: Preset) => void
}) {
  return (
    <ul className="flex flex-col">
      {presets.map((preset) => {
        const groups: EntryGroups = [
          [{ key: 'edit', label: m.presets_edit(), icon: PencilIcon, run: () => onEdit(preset) }],
          [
            {
              key: 'delete',
              label: m.presets_delete(),
              icon: Trash2Icon,
              destructive: true,
              run: () => onDelete(preset),
            },
          ],
        ]
        return (
          <EntryContextMenu key={preset.id} groups={groups} render={<li className="flex items-start gap-1 py-1" />}>
            <span className="flex min-w-0 flex-1 flex-col gap-0.5 py-1.5">
              <span className="wrap-anywhere">{preset.name}</span>
              {preset.notes.length > 0 && (
                <span className="text-xs text-pretty text-muted-foreground">{notesOf(preset.notes).join(' ')}</span>
              )}
            </span>
            <EntryMenu label={m.presets_menu({ name: preset.name })} groups={groups} />
          </EntryContextMenu>
        )
      })}
    </ul>
  )
}

/** Picks files with presets, imports them and says what came of it; `elements` go anywhere on the page. */
function usePresetImport(onImported: () => Promise<void>) {
  const input = useRef<HTMLInputElement>(null)
  const [done, setDone] = useState(0)
  const [showsResult, setShowsResult] = useState(false)
  const load = useMutation({
    mutationFn: (files: readonly File[]) => importFiles(files, setDone),
    onSuccess: async () => {
      setShowsResult(true)
      await onImported()
    },
  })
  const total = load.variables?.length ?? 0
  return {
    pick: () => input.current?.click(),
    pending: load.isPending,
    progress: load.isPending
      ? m.presets_importing({ done: formatCount(done + 1), total: formatCount(total) })
      : undefined,
    elements: (
      <>
        {/* The picker can be opened only through a file input. */}
        <input
          ref={input}
          type="file"
          multiple
          accept={PRESET_FILES}
          hidden
          onChange={({ currentTarget }) => {
            const files = Array.from(currentTarget.files ?? [])
            currentTarget.value = ''
            if (files.length > 0) load.mutate(files)
          }}
        />
        <ImportResultDialog open={showsResult} onOpenChange={setShowsResult} result={load.data} />
      </>
    ),
  }
}

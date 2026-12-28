import { useQuery } from '@tanstack/react-query'
import { TriangleAlertIcon, UsersIcon } from 'lucide-react'
import { type ReactNode, useId, useState } from 'react'

import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Field, FieldContent, FieldDescription, FieldGroup, FieldLabel } from '@/components/ui/field'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Separator } from '@/components/ui/separator'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import { librariesQuery, startImport } from '@/lib/api/endpoints'
import type { Import, ImportOptions, ImportPreview as Preview } from '@/lib/api/schema.gen'
import { formatBytes, formatCount, formatList } from '@/lib/format'
import { importUploads } from '@/lib/import'
import type { FoundFile } from '@/lib/upload/dropped'
import { m } from '@/paraglide/messages'

import { DiscardButton, Expiry, Step } from './import-step'
import { PickFiles } from './pick-files'
import { useImportStep } from './use-import-step'

type Target = 'rules' | 'personal' | 'shared'

/** What the files hold, and what of it the user wants. Nothing has changed until they start it. */
export function ImportPreview({ current }: { current: Import }) {
  const { preview } = current
  const step = useImportStep()
  const [albums, setAlbums] = useState(preview?.takeout ?? false)
  const [archived, setArchived] = useState(true)
  const [others, setOthers] = useState(true)
  const [target, setTarget] = useState<Target>('rules')
  if (!preview) return null
  const options: ImportOptions = { albums, archived, others, library: target === 'rules' ? null : target }
  const onPicked = (found: FoundFile[]) => importUploads.add(current.id, found)
  return (
    <Step title={m.import_preview_title()} description={m.import_preview_description()}>
      <Warnings preview={preview} onPicked={current.folder == null ? onPicked : undefined} />
      <dl className="grid grid-cols-2 gap-x-4 gap-y-5 sm:grid-cols-4">
        <Figure label={m.import_photos()} value={formatCount(preview.photos)} />
        <Figure label={m.import_videos()} value={formatCount(preview.videos)} />
        <Figure label={preview.takeout ? m.import_albums() : m.import_folders()} value={formatCount(preview.albums)} />
        <Figure label={m.import_new_bytes()} value={formatBytes(preview.newBytes)} />
      </dl>
      <Details preview={preview} />
      <Separator />
      <FieldGroup className="gap-5">
        {preview.albums > 0 && (
          <Choice
            label={preview.takeout ? m.import_option_albums() : m.import_option_folders()}
            description={preview.takeout ? m.import_option_albums_description() : m.import_option_folders_description()}
            checked={albums}
            onChange={setAlbums}
          />
        )}
        {albums && current.sharedAlbums.length > 0 && (
          <Alert>
            <UsersIcon />
            <AlertTitle>{m.import_shared_albums_title()}</AlertTitle>
            <AlertDescription className="wrap-anywhere">
              {m.import_shared_albums({ names: formatList(current.sharedAlbums.map(({ name }) => name)) })}
            </AlertDescription>
          </Alert>
        )}
        {preview.archived > 0 && (
          <Choice
            label={m.import_option_archived({ count: preview.archived, shown: formatCount(preview.archived) })}
            description={m.import_option_archived_description()}
            checked={archived}
            onChange={setArchived}
          />
        )}
        {preview.fromOthers > 0 && (
          <Choice
            label={m.import_option_others({ count: preview.fromOthers, shown: formatCount(preview.fromOthers) })}
            description={m.import_option_others_description()}
            checked={others}
            onChange={setOthers}
          />
        )}
        <LibraryChoice value={target} onChange={setTarget} />
      </FieldGroup>
      <Expiry current={current} />
      <div className="flex flex-wrap justify-end gap-2">
        <DiscardButton current={current} />
        <Button
          disabled={step.isPending || preview.photos + preview.videos === 0}
          onClick={() => step.mutate(() => startImport(current.id, options))}
        >
          {step.isPending && <Spinner data-icon="inline-start" />}
          {m.import_start()}
        </Button>
      </div>
    </Step>
  )
}

function Figure({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex flex-col-reverse">
      <dt className="text-sm text-muted-foreground">{label}</dt>
      <dd className="text-headline tabular-nums">{value}</dd>
    </div>
  )
}

/** What needs a look before the start: parts that are missing, and archives that are damaged. */
function Warnings({ preview, onPicked }: { preview: Preview; onPicked: ((found: FoundFile[]) => void) | undefined }) {
  const { missingParts, brokenArchives, withoutFile } = preview
  if (missingParts.length === 0 && brokenArchives.length === 0 && withoutFile === 0) return null
  return (
    <Alert>
      <TriangleAlertIcon />
      <AlertTitle>{m.import_incomplete_title()}</AlertTitle>
      <AlertDescription className="flex flex-col gap-3 wrap-anywhere">
        {missingParts.length > 0 && <span>{m.import_missing_parts({ names: formatList(missingParts) })}</span>}
        {brokenArchives.length > 0 && <span>{m.import_broken_archives({ names: formatList(brokenArchives) })}</span>}
        {withoutFile > 0 && (
          <span>{m.import_without_file({ count: withoutFile, shown: formatCount(withoutFile) })}</span>
        )}
        <span>{m.import_incomplete_advice()}</span>
        {onPicked && <PickFiles secondary onPicked={onPicked} />}
      </AlertDescription>
    </Alert>
  )
}

function Details({ preview }: { preview: Preview }) {
  const lines: [number, (inputs: { count: number; shown: string }) => string][] = [
    [preview.alreadyThere, m.import_detail_already_there],
    [preview.sidecars, m.import_detail_sidecars],
    // The files of a Takeout only have the date of the export.
    [preview.withoutDate, preview.takeout ? m.import_detail_without_date_google : m.import_detail_without_date],
    [preview.withoutData, m.import_detail_without_data],
    [preview.deletedBefore, m.import_detail_deleted_before],
    [preview.trashed, m.import_detail_trashed],
    [preview.locked, m.import_detail_locked],
    [preview.unreadable, m.import_detail_unreadable],
    [preview.otherFiles, m.import_detail_other_files],
  ]
  const shown = lines.filter(([count]) => count > 0)
  if (shown.length === 0) return null
  return (
    <ul className="flex list-disc flex-col gap-1.5 pl-5 text-sm text-pretty marker:text-muted-foreground">
      {shown.map(([count, line]) => {
        const text = line({ count, shown: formatCount(count) })
        return <li key={text}>{text}</li>
      })}
    </ul>
  )
}

function Choice({
  label,
  description,
  checked,
  onChange,
}: {
  label: string
  description: ReactNode
  checked: boolean
  onChange: (checked: boolean) => void
}) {
  const id = useId()
  return (
    <Field orientation="horizontal">
      <FieldContent>
        <FieldLabel htmlFor={id}>{label}</FieldLabel>
        <FieldDescription id={`${id}-about`}>{description}</FieldDescription>
      </FieldContent>
      <Switch id={id} aria-describedby={`${id}-about`} checked={checked} onCheckedChange={onChange} />
    </Field>
  )
}

/** Where new photos go; only who is in the shared library has a choice. */
function LibraryChoice({ value, onChange }: { value: Target; onChange: (value: Target) => void }) {
  const id = useId()
  const libraries = useQuery(librariesQuery)
  if (!libraries.data?.some(({ kind }) => kind === 'shared')) return null
  const items: { value: Target; label: string }[] = [
    { value: 'rules', label: m.import_library_rules() },
    { value: 'personal', label: m.import_library_personal() },
    { value: 'shared', label: m.import_library_shared() },
  ]
  return (
    <Field>
      <FieldLabel htmlFor={id}>{m.import_library()}</FieldLabel>
      <Select items={items} value={value} onValueChange={(next) => next !== null && onChange(next)}>
        <SelectTrigger id={id} className="w-full sm:w-80">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {items.map((item) => (
            <SelectItem key={item.value} value={item.value}>
              {item.label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <FieldDescription>{m.import_library_description()}</FieldDescription>
    </Field>
  )
}

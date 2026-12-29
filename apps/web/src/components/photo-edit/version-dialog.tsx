import { NameDialog } from '@/components/name-dialog'
import type { PhotoVersion } from '@/lib/api/schema.gen'
import type { EditState } from '@/lib/photo-edit'
import {
  freeName,
  MAX_VERSIONS,
  needsName,
  newVersionNameError,
  suggestedName,
  VERSION_NAME_MAX,
  versionNameError,
  versionOf,
} from '@/lib/versions'
import { m } from '@/paraglide/messages'

/** Says that a name is taken from the state that has it. */
const movesTo = (name: string, taken: readonly string[]) =>
  taken.includes(name) ? m.version_moves({ name }) : undefined

/** Asks for the name to keep a state of a photo under. */
export function KeepVersionDialog({
  state,
  versions,
  onClose,
  onKeep,
}: {
  /** The state, while the dialog is open. */
  state: EditState | undefined
  versions: readonly PhotoVersion[]
  onClose: () => void
  onKeep: (name: string) => Promise<void>
}) {
  const taken = versions.map(({ name }) => name)
  return (
    <NameDialog
      open={state !== undefined}
      onOpenChange={(open) => open || onClose()}
      title={m.version_keep()}
      submit={m.version_keep_submit()}
      initial={state && suggestedName(state.style, taken)}
      maxLength={VERSION_NAME_MAX}
      check={(name) => newVersionNameError(name, taken)}
      describe={(name) => movesTo(name, taken)}
      onSubmit={onKeep}
    />
  )
}

/** Asks for the name to save an edit under, which keeps the state before it, too. */
export function SaveVersionDialog({
  open,
  state,
  before,
  versions,
  onOpenChange,
  onSave,
}: {
  open: boolean
  state: EditState
  before: EditState
  versions: readonly PhotoVersion[]
  onOpenChange: (open: boolean) => void
  /** Gets the name for the state before if that is to be given one. */
  onSave: (name: string, earlier: string | undefined) => void
}) {
  const taken = versions.map(({ name }) => name)
  const isUnnamed = needsName(before, state, versions)
  /** What the state before is called beside a new version of `name`, if there is room for both. */
  const earlierOf = (name: string) =>
    isUnnamed && new Set([...taken, name]).size < MAX_VERSIONS ? freeName([...taken, name]) : undefined
  const own = versionOf(versions, state)?.name
  return (
    <NameDialog
      open={open}
      onOpenChange={onOpenChange}
      title={m.version_save_title()}
      submit={m.ui_save()}
      initial={own ?? suggestedName(state.style, isUnnamed ? [...taken, freeName(taken)] : taken)}
      maxLength={VERSION_NAME_MAX}
      check={(name) => newVersionNameError(name, taken)}
      describe={(name) => {
        const earlier = earlierOf(name)
        const said = [
          name === own ? undefined : movesTo(name, taken),
          earlier === undefined ? undefined : m.version_save_earlier({ name: earlier }),
        ].filter((words) => words !== undefined)
        return said.length > 0 ? said.join(' ') : undefined
      }}
      onSubmit={async (name) => onSave(name, earlierOf(name))}
    />
  )
}

/** Asks for another name of a version. */
export function RenameVersionDialog({
  name,
  versions,
  onClose,
  onRename,
}: {
  /** The name it has, while the dialog is open. */
  name: string | undefined
  versions: readonly PhotoVersion[]
  onClose: () => void
  onRename: (from: string, to: string) => Promise<void>
}) {
  return (
    <NameDialog
      open={name !== undefined}
      onOpenChange={(open) => open || onClose()}
      title={m.version_rename_title()}
      submit={m.ui_save()}
      initial={name}
      maxLength={VERSION_NAME_MAX}
      check={(next) =>
        versionNameError(next) ??
        (versions.some((other) => other.name !== name && other.name === next.trim()) ? m.version_taken() : undefined)
      }
      onSubmit={async (next) => {
        if (name !== undefined && next !== name) await onRename(name, next)
      }}
    />
  )
}

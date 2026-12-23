import { useState } from 'react'

import { PersonDialog } from '@/components/people/person-dialog'
import type { Asset, AssetFace, Command, FacePlace } from '@/lib/api/schema.gen'
import { usePeopleEdit } from '@/lib/commands/use-people-edit'
import { isCutAway } from '@/lib/face-tags'
import { uuidv7 } from '@/lib/uuid'
import { m } from '@/paraglide/messages'

import { FaceEditor } from './face-editor'
import type { ShownPhoto } from './face-tags'

/** The picture the asset shows, which the places in it are in. */
const pictureOf = (asset: Asset) => asset.edit?.rendering?.geometryId

/** Puts a frame around somebody and then asks who it is. */
export function AddPerson({ asset, shown, onDone }: { asset: Asset; shown: ShownPhoto; onDone: () => void }) {
  const edit = usePeopleEdit()
  const [faceId] = useState(uuidv7)
  const [place, setPlace] = useState<FacePlace>()
  const [asking, setAsking] = useState(false)
  // The frame went through but not the name; what is left is to say who it is.
  const added = asset.faces.some((face) => face.id === faceId)

  const name = async (command: Command) => {
    if (!place) return false
    const frame: Command = { type: 'addFace', assetId: asset.id, faceId, place, geometryId: pictureOf(asset) }
    const done = await edit.run(added ? [command] : [frame, command], m.face_added())
    if (done) onDone()
    return done
  }
  const faces = { by: 'ids' as const, faceIds: [faceId] }
  return (
    <>
      <FaceEditor
        shown={shown}
        faces={asset.faces.filter((face) => !isCutAway(face))}
        submit={m.face_editor_continue()}
        onSubmit={(next) => {
          setPlace(next)
          setAsking(true)
        }}
        onCancel={onDone}
      />
      <PersonDialog
        open={asking}
        onOpenChange={(open) => {
          setAsking(open)
          if (!open && added) onDone()
        }}
        title={m.person_name_title()}
        submit={m.ui_save()}
        libraryId={asset.libraryId}
        onPerson={(person) => name({ type: 'assignFaces', personId: person.id, faces })}
        onName={(next) => name({ type: 'createPerson', personId: uuidv7(), faces, name: next })}
      />
    </>
  )
}

/** Moves and resizes a frame somebody drew. */
export function MoveFrame({
  asset,
  face,
  shown,
  onDone,
}: {
  asset: Asset
  face: AssetFace
  shown: ShownPhoto
  onDone: () => void
}) {
  const edit = usePeopleEdit()
  const [start] = useState<FacePlace>(() => {
    const { left, top, width, height } = face
    return { left, top, width, height }
  })
  const save = async (place: FacePlace) => {
    const move: Command = { type: 'moveFace', faceId: face.id, place, geometryId: pictureOf(asset) }
    if (place === start || (await edit.run([move], m.face_frame_moved()))) onDone()
  }
  return (
    <FaceEditor
      shown={shown}
      faces={asset.faces.filter((other) => other.id !== face.id && !isCutAway(other))}
      start={start}
      submit={m.ui_save()}
      pending={edit.pending}
      onSubmit={(place) => void save(place)}
      onCancel={onDone}
    />
  )
}

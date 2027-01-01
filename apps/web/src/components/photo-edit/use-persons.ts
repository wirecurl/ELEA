import { useEffect, useState } from 'react'

import type { PhotoPerson } from '@/lib/api/schema.gen'
import type { Subject } from '@/lib/color/subject'
import { frameOf, middleOfPerson, personAt } from '@/lib/persons'
import type { Draft, Rect, Size } from '@/lib/photo-edit'
import { loadSubject } from '@/lib/subjects'

import type { SubjectTool } from './use-subject'

interface Place {
  map: Subject
  /** On them, for their letter. */
  middle: number[] | undefined
}

/** Somebody in the photo who can be chosen. */
export interface Found {
  person: PhotoPerson
  /** Around them, in the frame of the photo as it is turned. */
  frame: Rect
  /** Where they are, once that is loaded. */
  place: Place | undefined
  isFree: boolean
}

export interface PersonTool {
  /** From left to right as the photo lies, which their letters follow. */
  persons: readonly Found[]
  /** All but the chosen one is to be the mask. */
  isBackground: boolean
  /** Which of them has the pointer or the focus, if any. */
  pointed: number
  point: (index: number) => void
  choose: (index: number) => void
  /** Who is at a place of the photo, -1 for nobody who can be chosen. */
  at: (place: readonly number[]) => number
  stop: () => void
}

/** The persons of the photo while one of them is to be chosen for a mask. */
export function usePersons(
  assetId: string,
  tool: SubjectTool,
  draft: Draft | undefined,
  size: Size | undefined,
): PersonTool | undefined {
  const { choice } = tool
  const [pointed, setPointed] = useState<{ of: typeof choice; map: string }>()
  const places = usePlaces(assetId, choice?.persons)
  if (!choice || !draft || !size) return undefined
  const persons = choice.persons
    .map((person) => ({
      person,
      frame: frameOf(person, draft, size),
      place: places.get(person.map),
      isFree: tool.canChoose(person),
    }))
    .toSorted((a, b) => a.frame.left + a.frame.width / 2 - (b.frame.left + b.frame.width / 2))
  const choose = (index: number) => {
    const chosen = persons.at(index)
    if (index >= 0 && chosen?.isFree) tool.choose(chosen.person)
  }
  return {
    persons,
    isBackground: choice.of.isBackground,
    pointed: pointed?.of === choice ? persons.findIndex(({ person }) => person.map === pointed?.map) : -1,
    point: (index) => setPointed(index < 0 ? undefined : { of: choice, map: persons[index].person.map }),
    choose,
    at: (at) => {
      const index = personAt(
        persons.map(({ place }) => place?.map),
        at,
      )
      return index >= 0 && persons[index].isFree ? index : -1
    },
    stop: tool.drop,
  }
}

const NO_PLACES: ReadonlyMap<string, Place> = new Map()

/** Where each of them is, by the names of their maps, as soon as that is known. */
function usePlaces(assetId: string, persons: readonly PhotoPerson[] | undefined): ReadonlyMap<string, Place> {
  const [found, setFound] = useState<{ of: typeof persons; places: ReadonlyMap<string, Place> }>()
  useEffect(() => {
    if (!persons) return
    let isWanted = true
    for (const { map: name } of persons) {
      loadSubject(assetId, name).then(
        (map) => {
          if (!isWanted) return
          const place = { map, middle: middleOfPerson(map) }
          setFound((held) => ({
            of: persons,
            places: new Map([...(held?.of === persons ? held.places : NO_PLACES), [name, place]]),
          }))
        },
        // They can still be chosen from the list.
        () => undefined,
      )
    }
    return () => {
      isWanted = false
    }
  }, [assetId, persons])
  return found && found.of === persons ? found.places : NO_PLACES
}

import { describe, expect, it } from 'vitest'

import type { Adjustments, EditStyle, Mask } from '@/lib/api/schema.gen'

import cases from '../../../../crates/protocol/process-cases.json'
import { tidyStyle } from './edit-style'
import { agreed, exposedBy, newestProcess, processOf } from './process'

interface State {
  adjustments?: Adjustments
  style?: EditStyle
  masks?: Mask[]
}

const tidied = ({ adjustments = {}, style, masks = [] }: State) => ({
  adjustments,
  style: style && tidyStyle(style),
  masks,
})

describe('how exposure changes light', () => {
  it.each(cases)('is settled as on the server: $name', ({ editing, before, after, result }) => {
    const process = before ? processOf(before, newestProcess(editing)) : (after as State).adjustments?.process
    expect(tidied(agreed<State>(after, process))).toEqual(tidied(result))
  })

  it('is new for the first exposure, and stays that of one that is there', () => {
    const newest = newestProcess(12)
    expect(processOf({ adjustments: { tint: 5 } }, newest)).toBe(2)
    expect(processOf({ adjustments: { tint: 5 } }, newestProcess(11))).toBeUndefined()
    expect(processOf({ adjustments: { exposure: 1 } }, newest)).toBeUndefined()
    const masks = [{ adjustments: { exposure: 1 } }]
    expect(processOf({ masks }, newest)).toBeUndefined()
    expect(processOf({ adjustments: { process: 2 }, masks }, undefined)).toBe(2)
  })

  it('is told beside an exposure set by hand, and nowhere else', () => {
    expect(exposedBy({ tint: 5, exposure: 0.5 }, 2)).toEqual({ exposure: 0.5, process: 2, tint: 5 })
    expect(exposedBy({ exposure: 0.5, process: 2 }, undefined)).toEqual({ exposure: 0.5 })
    expect(exposedBy({ tint: 5 }, 2)).toEqual({ tint: 5 })
  })
})

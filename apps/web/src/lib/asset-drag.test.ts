import { describe, expect, it } from 'vitest'

import { ASSETS_TYPE, carriesAssets, putAssets, takeAssets } from './asset-drag'

const carrying = (data: string) => {
  const transfer = new DataTransfer()
  transfer.setData(ASSETS_TYPE, data)
  return transfer
}

describe('asset drags', () => {
  it('carries the ids it was given', () => {
    const transfer = new DataTransfer()
    putAssets(transfer, ['a', 'b'])

    expect(carriesAssets(transfer)).toBe(true)
    expect(takeAssets(transfer)).toEqual(['a', 'b'])
  })

  it('tells a drag of something else apart', () => {
    const transfer = new DataTransfer()
    transfer.setData('text/plain', 'a')

    expect(carriesAssets(transfer)).toBe(false)
    expect(carriesAssets(null)).toBe(false)
    expect(takeAssets(transfer)).toBeUndefined()
  })

  it.each(['', 'not json', '{"ids":["a"]}', '[]', '["a",2]', '["a",""]', 'null'])('takes no ids from %j', (data) => {
    expect(takeAssets(carrying(data))).toBeUndefined()
  })
})

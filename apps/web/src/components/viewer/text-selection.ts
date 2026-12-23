import { type PlacedLine, separatorBefore, type TextPlace } from '@/lib/photo-text'

const wordsIn = (layer: Element) => [...layer.querySelectorAll<HTMLElement>('[data-word]')]

const idOf = ({ line, word }: TextPlace) => `${line}-${word}`

/** The characters of the word at `place`, which the element around them holds alone. */
const charactersAt = (layer: Element, place: TextPlace) =>
  layer.querySelector(`[data-word="${idOf(place)}"]`)?.firstChild ?? undefined

/** Which word `node` belongs to, in the layer. */
function placeOf(layer: Element, node: Node | null, offset: number): TextPlace | undefined {
  const element = node instanceof Element ? node : node?.parentElement
  const word = element?.closest<HTMLElement>('[data-word]')
  if (!word || !layer.contains(word)) return undefined
  const [line, at] = (word.dataset.word ?? '').split('-').map(Number)
  return line === undefined || at === undefined ? undefined : { line, word: at, offset }
}

/** Where the selection began, when that is in the text of `layer`. */
export function ownsSelection(layer: Element): TextPlace | undefined {
  const selection = getSelection()
  return selection ? placeOf(layer, selection.anchorNode, selection.anchorOffset) : undefined
}

export function select(layer: Element, from: TextPlace, to: TextPlace) {
  const [start, end] = [charactersAt(layer, from), charactersAt(layer, to)]
  if (start && end) getSelection()?.setBaseAndExtent(start, from.offset, end, to.offset)
}

const lengthAt = (layer: Element, place: TextPlace) => (charactersAt(layer, place)?.textContent ?? '').length

export const selectWord = (layer: Element, place: TextPlace) =>
  select(layer, { ...place, offset: 0 }, { ...place, offset: lengthAt(layer, place) })

/** Selects the row of the photo `place` is in, whose parts may stand far apart. */
export function selectLine(layer: Element, lines: readonly PlacedLine[], place: TextPlace) {
  let [first, last] = [place.line, place.line]
  while (first > 0 && lines[first]?.goesOn) first -= 1
  while (lines[last + 1]?.goesOn) last += 1
  const end = { line: last, word: (lines[last]?.words.length ?? 1) - 1, offset: 0 }
  select(layer, { line: first, word: 0, offset: 0 }, { ...end, offset: lengthAt(layer, end) })
}

export function selectAll(layer: Element) {
  const words = wordsIn(layer)
  const [start, end] = [words[0]?.firstChild, words.at(-1)?.firstChild]
  if (start && end) getSelection()?.setBaseAndExtent(start, 0, end, end.textContent?.length ?? 0)
}

/** What is selected, with a line for each row of the photo rather than one for each word, as the browser has it. */
export function copiedText(layer: Element, lines: readonly PlacedLine[]): string {
  const selection = getSelection()
  if (!selection || selection.isCollapsed) return ''
  const range = selection.getRangeAt(0)
  let copied = ''
  for (const word of wordsIn(layer)) {
    const characters = word.firstChild
    const place = placeOf(layer, word, 0)
    if (!characters || !place || !range.intersectsNode(characters)) continue
    const text = characters.textContent ?? ''
    const part = text.slice(
      characters === range.startContainer ? range.startOffset : 0,
      characters === range.endContainer ? range.endOffset : undefined,
    )
    if (copied !== '') copied += separatorBefore(lines, place.line, place.word)
    copied += part
  }
  return copied.trim()
}

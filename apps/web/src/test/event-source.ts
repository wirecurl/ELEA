/** Stands in for the browser's `EventSource`: it never connects, and tests send its events and errors. */
export class FakeEventSource extends EventTarget {
  static readonly CONNECTING = 0
  static readonly OPEN = 1
  static readonly CLOSED = 2
  /** Every stream opened since the test began. */
  static opened: FakeEventSource[] = []

  readonly url: string
  readyState = FakeEventSource.CONNECTING

  constructor(url: string) {
    super()
    this.url = url
    FakeEventSource.opened.push(this)
  }

  change(seq: number) {
    this.readyState = FakeEventSource.OPEN
    this.dispatchEvent(new MessageEvent('change', { data: JSON.stringify({ seq }) }))
  }

  fail(readyState: number) {
    this.readyState = readyState
    this.dispatchEvent(new Event('error'))
  }

  close() {
    this.readyState = FakeEventSource.CLOSED
  }
}

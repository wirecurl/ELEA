import { vi } from 'vitest'

interface Answer {
  status: number
  headers?: Record<string, string>
  body?: unknown
  /** The connection drops instead of answering. */
  drop?: boolean
}

interface Sent {
  method: string
  url: string
  headers: Record<string, string>
  size: number | undefined
}

/** Stands in for `XMLHttpRequest`, answering each request with the next scripted answer. Returns what was sent. */
export function fakeXhr(answers: Answer[]) {
  const sent: Sent[] = []
  class FakeXhr extends EventTarget {
    readonly upload = new EventTarget()
    status = 0
    responseText = ''
    #method = ''
    #url = ''
    #headers: Record<string, string> = {}
    #answer: Answer | undefined

    open(method: string, url: string) {
      this.#method = method
      this.#url = url
    }

    setRequestHeader(name: string, value: string) {
      this.#headers[name] = value
    }

    getResponseHeader(name: string) {
      return this.#answer?.headers?.[name] ?? null
    }

    send(body: Blob | null) {
      sent.push({ method: this.#method, url: this.#url, headers: this.#headers, size: body?.size })
      const answer = answers.shift()
      if (!answer) throw new Error(`unexpected request: ${this.#method} ${this.#url}`)
      this.#answer = answer
      setTimeout(() => {
        if (answer.drop) {
          this.dispatchEvent(new Event('error'))
          return
        }
        const progress = new Event('progress')
        Object.defineProperty(progress, 'loaded', { value: body?.size ?? 0 })
        this.upload.dispatchEvent(progress)
        this.status = answer.status
        this.responseText = answer.body === undefined ? '' : JSON.stringify(answer.body)
        this.dispatchEvent(new Event('load'))
      }, 0)
    }

    abort() {
      this.dispatchEvent(new Event('abort'))
    }
  }
  vi.stubGlobal('XMLHttpRequest', FakeXhr)
  return sent
}

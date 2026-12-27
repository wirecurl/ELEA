/** Numbers what a worker is asked, and gives each its answer. */
export class Asking<Request extends object, Answer extends { id: number }> {
  readonly #start: () => Worker
  readonly #waiting = new Map<number, { resolve: (answer: Answer) => void; reject: (error: Error) => void }>()
  #worker: Worker | undefined
  #nextId = 0

  /** `start` makes a worker once it is needed, and another after one that could not be loaded. */
  constructor(start: () => Worker) {
    this.#start = start
  }

  ask(request: Request, transfer: Transferable[] = []): Promise<Answer> {
    this.#worker ??= this.#started()
    const [id, worker] = [this.#nextId++, this.#worker]
    return new Promise((resolve, reject) => {
      this.#waiting.set(id, { resolve, reject })
      worker.postMessage({ ...request, id }, transfer)
    })
  }

  /** Lets go of the worker; what it was asked is never answered. */
  end(): void {
    this.#worker?.terminate()
    this.#worker = undefined
    this.#waiting.clear()
  }

  #started(): Worker {
    const worker = this.#start()
    worker.addEventListener('message', ({ data }: MessageEvent<Answer>) => {
      this.#waiting.get(data.id)?.resolve(data)
      this.#waiting.delete(data.id)
    })
    // Without its script, as when the network is gone.
    worker.addEventListener('error', ({ message }) => {
      this.#worker = undefined
      for (const { reject } of this.#waiting.values()) reject(new Error(message))
      this.#waiting.clear()
    })
    return worker
  }
}

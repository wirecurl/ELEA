import EleaEngine
import Foundation
import Synchronization

/// What came of an upload; no answer when it broke off.
nonisolated struct SentAnswer: Sendable {
    let id: String
    let answer: Answer?
    let mayCost: Bool
}

nonisolated enum SenderEvent: Sendable {
    case answer(SentAnswer)
    /// All that happened while the app was closed has been told.
    case caughtUp
}

/// Hands files to the system, which sends them while the app is closed as well.
nonisolated protocol FileSender: Sendable {
    var events: AsyncStream<SenderEvent> { get }
    /// The ids of what is on its way, also from an earlier launch.
    func sending() async -> [String]
    /// Sends the bytes of `body`; over mobile data only if it `mayCost`.
    func send(_ upload: Upload, body: URL, mayCost: Bool)
    /// Gives up those uploads, or all. No answer comes for them.
    func cancel(_ ids: [String]?) async
}

nonisolated final class SystemSender: NSObject, FileSender {
    static let identifier = (Bundle.main.bundleIdentifier ?? "elea") + ".backup"

    let events: AsyncStream<SenderEvent>
    private let told: AsyncStream<SenderEvent>.Continuation
    private let bodies = Mutex<[Int: Data]>([:])
    /// Made when it is needed first: the system then tells it what happened while the app was closed.
    private let session = Mutex<URLSession?>(nil)

    override init() {
        (events, told) = AsyncStream.makeStream()
        super.init()
    }

    func sending() async -> [String] { await opened.allTasks.compactMap { Label($0)?.id } }

    func send(_ upload: Upload, body: URL, mayCost: Bool) {
        guard let url = URL(string: upload.url), let label = Label(id: upload.id, mayCost: mayCost).text else {
            told.yield(.answer(SentAnswer(id: upload.id, answer: nil, mayCost: mayCost)))
            return
        }
        var request = URLRequest(url: url)
        request.httpMethod = upload.method
        for (name, value) in upload.headers { request.setValue(value, forHTTPHeaderField: name) }
        request.allowsCellularAccess = mayCost
        request.allowsExpensiveNetworkAccess = mayCost
        request.allowsConstrainedNetworkAccess = false
        let task = opened.uploadTask(with: request, fromFile: body)
        task.taskDescription = label
        task.countOfBytesClientExpectsToSend = Int64(upload.length)
        task.countOfBytesClientExpectsToReceive = 1024
        task.resume()
    }

    func cancel(_ ids: [String]?) async {
        for task in await opened.allTasks {
            if let ids, let label = Label(task), !ids.contains(label.id) { continue }
            task.cancel()
        }
    }

    private var opened: URLSession {
        session.withLock { session in
            if let session { return session }
            let configuration = URLSessionConfiguration.background(withIdentifier: Self.identifier)
            configuration.sessionSendsLaunchEvents = true
            configuration.isDiscretionary = false
            // The radio is awake for less time than with one after the other.
            configuration.httpMaximumConnectionsPerHost = 3
            // The server keeps a part of an upload for a day.
            configuration.timeoutIntervalForResource = 24 * 60 * 60
            configuration.urlCache = nil
            configuration.httpShouldSetCookies = false
            let made = URLSession(configuration: configuration, delegate: self, delegateQueue: nil)
            session = made
            return made
        }
    }
}

extension SystemSender: URLSessionDataDelegate {
    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        // The server answers with a line; what is longer comes from something else on the way.
        bodies.withLock { bodies in
            let known = bodies[dataTask.taskIdentifier] ?? Data()
            if known.count < 64 << 10 { bodies[dataTask.taskIdentifier] = known + data }
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: (any Error)?) {
        let body = bodies.withLock { $0.removeValue(forKey: task.taskIdentifier) } ?? Data()
        guard let label = Label(task) else { return }
        // By the app, which knows, or by the person, who swiped it away; the next start then finds nothing on its way.
        if (error as? URLError)?.code == .cancelled { return }
        let response = error == nil ? task.response as? HTTPURLResponse : nil
        let answer = response.map { response in
            Answer(
                status: UInt16(clamping: response.statusCode),
                retryAfter: response.value(forHTTPHeaderField: "Retry-After").flatMap(UInt64.init),
                body: body
            )
        }
        told.yield(.answer(SentAnswer(id: label.id, answer: answer, mayCost: label.mayCost)))
    }

    func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) { told.yield(.caughtUp) }
}

/// What a task remembers of its upload when the app has ended meanwhile.
private nonisolated struct Label: Codable {
    let id: String
    let mayCost: Bool

    init(id: String, mayCost: Bool) {
        self.id = id
        self.mayCost = mayCost
    }

    init?(_ task: URLSessionTask) {
        guard let text = task.taskDescription, let label = try? JSONDecoder().decode(Label.self, from: Data(text.utf8)) else { return nil }
        self = label
    }

    var text: String? { (try? JSONEncoder().encode(self)).map { String(decoding: $0, as: UTF8.self) } }
}

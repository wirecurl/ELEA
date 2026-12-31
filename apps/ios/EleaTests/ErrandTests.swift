import Foundation
import Synchronization
import Testing

@testable import Elea

@Suite(.serialized)
struct ErrandTests {
    private let errand = Errand(
        uploads: URL(string: "https://photos.example.com/api/uploads") ?? .temporaryDirectory,
        authorization: "Bearer the token",
        screenshots: true,
        videos: true,
        overMobile: false,
        since: Data([1])
    )

    private func file(_ id: String, _ role: PhotoRole = .photo, name: String? = "IMG_1.HEIC", isScreenshot: Bool = false) -> PhotoFacts {
        PhotoFacts(localId: id, role: role, name: name, created: Date(timeIntervalSince1970: 1_700_000_000.25), isScreenshot: isScreenshot)
    }

    @Test func `a request says what the server needs to know of a file`() {
        let request = errand.request(for: file("A/L0/001", .pairedVideo, name: "Grün 1.MOV"))
        #expect(request.url?.absoluteString == "https://photos.example.com/api/uploads")
        #expect(request.httpMethod == "POST")
        #expect(!request.allowsExpensiveNetworkAccess && !request.allowsConstrainedNetworkAccess)
        #expect(
            request.allHTTPHeaderFields == [
                "Authorization": "Bearer the token", "Content-Type": "application/octet-stream", "Elea-Resource-Role": "pairedVideo",
                "Elea-Local-Id": "A/L0/001", "Elea-Filename": "Gr%C3%BCn%201.MOV", "Elea-Created": "2023-11-14T22:13:20.250Z",
            ]
        )
        let screenshot = errand.request(for: PhotoFacts(localId: "a", role: .photo, name: nil, created: nil, isScreenshot: true))
        #expect(screenshot.value(forHTTPHeaderField: "Elea-Camera-Photo") == "?0")
        #expect(screenshot.value(forHTTPHeaderField: "Elea-Filename") == nil)
        #expect(screenshot.value(forHTTPHeaderField: "Elea-Created") == nil)
    }

    @Test func `asks for so many files at once as the server takes`() async throws {
        let files = (0..<201).map { file("\($0)") }
        let asked = Mutex<[Int]>([])
        Answers.next.withLock {
            $0 = { request in
                #expect(request.url?.absoluteString == "https://photos.example.com/api/uploads/check")
                #expect(request.value(forHTTPHeaderField: "Authorization") == "Bearer the token")
                let items = (try? JSONDecoder().decode([String: [[String: String]]].self, from: request.body))?["items"] ?? []
                asked.withLock { $0.append(items.count) }
                #expect(items.first?["role"] == "photo")
                let found = items.map { $0["localId"] == "7" || $0["localId"] == "200" ? #"{"found":"key"}"# : #"{"found":null}"# }
                return (200, #"{"items":[\#(found.joined(separator: ","))]}"#)
            }
        }
        #expect(try await errand.known(of: files, from: Answers.session) == [file("7"), file("200")])
        #expect(asked.withLock { $0 } == [200, 1])
        #expect(try await errand.known(of: [], from: Answers.session).isEmpty)
        #expect(asked.withLock { $0.count } == 2)
    }

    @Test(arguments: [(401, "{}"), (200, "<html>"), (200, #"{"items":[]}"#)])
    func `an answer that says nothing of the files is trouble`(status: Int, body: String) async {
        Answers.next.withLock { $0 = { _ in (status, body) } }
        await #expect(throws: (any Error).self) { try await errand.known(of: [file("a")], from: Answers.session) }
    }

    @Test func `lies in the keychain until it is taken back`() throws {
        try Errand.takeBack()
        #expect(try Errand.given() == nil)
        try errand.give()
        #expect(try Errand.given() == errand)
        try Errand.takeBack()
        #expect(try Errand.given() == nil)
    }
}

/// A server that answers as it is told.
private nonisolated final class Answers: URLProtocol {
    static let next = Mutex<(@Sendable (URLRequest) -> (Int, String))?>(nil)
    static var session: URLSession {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [Answers.self]
        return URLSession(configuration: configuration)
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}

    override func startLoading() {
        guard let (status, body) = Self.next.withLock({ $0 })?(request), let url = request.url,
            let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: nil)
        else { return }
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}

extension URLRequest {
    /// A protocol gets the body as a stream.
    fileprivate nonisolated var body: Data {
        guard let stream = httpBodyStream else { return httpBody ?? Data() }
        stream.open()
        defer { stream.close() }
        var (body, buffer) = (Data(), [UInt8](repeating: 0, count: 4096))
        while case let count = stream.read(&buffer, maxLength: buffer.count), count > 0 { body.append(contentsOf: buffer[..<count]) }
        return body
    }
}

import Foundation

/// What the app has the extension do: send new photos while the app is closed. It lies in the keychain, for the token of
/// the device is in it.
nonisolated struct Errand: Codable, Equatable, Sendable {
    /// Another one for each sign-in. What the extension did for one is nothing to the next.
    var id = UUID()
    /// Where files are sent to; `/check` behind it is where they are asked about.
    let uploads: URL
    let authorization: String
    let screenshots: Bool
    let videos: Bool
    /// Also over mobile data.
    let overMobile: Bool
    /// Up to where the app had looked at the photo library when it gave the errand.
    let since: Data

    private static let keychain = Keychain(service: "elea.errand")
    private static let account = "errand"

    static func given() throws -> Errand? {
        // One that another version of the app gave in another form is as good as none, until that app gives it anew.
        try keychain.load(account).flatMap { try? JSONDecoder().decode(Errand.self, from: $0) }
    }

    func give() throws { try Self.keychain.save(Self.account, JSONEncoder().encode(self)) }

    /// Whether the extension would do the same for the `other`.
    func isSame(as other: Errand) -> Bool {
        uploads == other.uploads && authorization == other.authorization && screenshots == other.screenshots && videos == other.videos
            && overMobile == other.overMobile
    }

    static func takeBack() throws { try keychain.delete(account) }
}

/// A file as the server is told of it, beside its bytes.
nonisolated struct PhotoFacts: Hashable, Sendable {
    let localId: String
    let role: PhotoRole
    let name: String?
    let created: Date?
    let isScreenshot: Bool
}

extension Errand {
    /// The request that carries the file; the system adds the bytes. As `facts` in `crates/library/src/backup.rs`.
    nonisolated func request(for file: PhotoFacts) -> URLRequest {
        var request = URLRequest(url: uploads)
        request.httpMethod = "POST"
        request.setValue(authorization, forHTTPHeaderField: "Authorization")
        request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
        request.setValue(file.role.rawValue, forHTTPHeaderField: "Elea-Resource-Role")
        request.setValue(file.localId, forHTTPHeaderField: "Elea-Local-Id")
        request.setValue(file.name?.addingPercentEncoding(withAllowedCharacters: .plain), forHTTPHeaderField: "Elea-Filename")
        if let created = file.created {
            request.setValue(
                created.formatted(Date.ISO8601FormatStyle(includingFractionalSeconds: true)),
                forHTTPHeaderField: "Elea-Created"
            )
        }
        request.allowsExpensiveNetworkAccess = overMobile
        request.allowsConstrainedNetworkAccess = false
        // Of the others the server finds out in the file.
        if file.isScreenshot { request.setValue("?0", forHTTPHeaderField: "Elea-Camera-Photo") }
        return request
    }

    /// Those of the files the server has under their ids.
    nonisolated func known(of files: [PhotoFacts], from session: URLSession = .shared) async throws -> Set<PhotoFacts> {
        var known: Set<PhotoFacts> = []
        for start in stride(from: 0, to: files.count, by: Check.most) {
            let part = Array(files[start..<min(start + Check.most, files.count)])
            var request = URLRequest(url: uploads.appending(path: "check"), timeoutInterval: 20)
            request.httpMethod = "POST"
            request.setValue(authorization, forHTTPHeaderField: "Authorization")
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.httpBody = try JSONEncoder().encode(Check(items: part.map { .init(localId: $0.localId, role: $0.role) }))
            let (body, response) = try await session.data(for: request)
            guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw URLError(.badServerResponse) }
            let answers = try JSONDecoder().decode(Checked.self, from: body).items
            guard answers.count == part.count else { throw URLError(.cannotParseResponse) }
            known.formUnion(zip(part, answers).filter { $1.found != nil }.map(\.0))
        }
        return known
    }

    private nonisolated struct Check: Encodable {
        /// The most files the server is asked about at once.
        static let most = 200

        struct Item: Encodable {
            let localId: String
            let role: PhotoRole
        }
        let items: [Item]
    }

    private nonisolated struct Checked: Decodable {
        struct Item: Decodable { let found: String? }
        let items: [Item]
    }
}

extension CharacterSet {
    /// What a header may carry as it is.
    fileprivate nonisolated static let plain = CharacterSet(
        charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-._~"
    )
}

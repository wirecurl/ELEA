import EleaEngine
import Observation

/// Photos that are shown in one grid and one by one: those of the library, of an album or a person, or what was found.
protocol PhotoSet: AnyObject, Observable {
    /// Nil until it was read for the first time.
    var timeline: Timeline? { get }
    var scope: PhotoScope { get }
    /// Where a search found the photo with this key, if that is in a text.
    func texts(of key: Int64) -> [FoundText]
}

extension PhotoSet {
    /// The album they are in, for what depends on it.
    var album: String? { if case .album(let id) = scope { id } else { nil } }
    /// The person they show, for what can be said about that.
    var person: String? { if case .person(let id) = scope { id } else { nil } }

    func texts(of key: Int64) -> [FoundText] { [] }
}

/// The albums of who is signed in, once a page asked for them.
@Observable
final class AlbumsState {
    fileprivate(set) var all: [Album]?

    subscript(id: String) -> Album? { all?.first { $0.id == id } }
}

/// What is in an album, kept up to date for as long as somebody holds on to it.
@Observable
final class OpenAlbum: PhotoSet {
    let id: String
    private(set) var timeline: Timeline?
    private(set) var order = AlbumOrder.oldest
    /// The server was asked for what is in it. It may not have answered, for which `problem` says why.
    private(set) var isAsked = false
    private(set) var problem: Problem?

    var scope: PhotoScope { .album(id: id) }

    @ObservationIgnored private let engine: any EngineProtocol
    @ObservationIgnored private lazy var rereading = Rereading { [weak self] in await self?.read() }

    fileprivate init(id: String, engine: any EngineProtocol) {
        self.id = id
        self.engine = engine
        engine.openAlbum(album: id)
    }

    isolated deinit { engine.closeAlbum(album: id) }

    func reread() async { await rereading.again() }

    /// Asks the server once more for what is in it.
    func retry() {
        isAsked = false
        engine.openAlbum(album: id)
        engine.closeAlbum(album: id)
    }

    func show(by order: AlbumOrder) async throws(Problem) {
        let (engine, id) = (engine, id)
        try await blocking { try engine.setAlbumOrder(album: id, order: order) }
        await reread()
    }

    fileprivate func heard(_ problem: Problem?) {
        isAsked = true
        self.problem = problem
    }

    private func read() async {
        let (engine, id) = (engine, id)
        let read = try? await blocking {
            let order = try engine.albumOrder(album: id)
            return (order, Timeline(try engine.photos(scope: .album(id: id)), hasMonths: order != .added))
        }
        // What was shown before stays where the store does not answer.
        guard let (order, timeline) = read else { return }
        if order != self.order { self.order = order }
        if timeline != self.timeline { self.timeline = timeline }
    }
}

/// The albums as the session keeps them.
final class Albums {
    let state = AlbumsState()
    private var isWanted = false
    private var open: [Weak<OpenAlbum>] = []
    private let engine: () -> (any EngineProtocol)?
    private lazy var rereading = Rereading { [weak self] in await self?.read() }

    init(engine: @escaping () -> (any EngineProtocol)?) { self.engine = engine }

    /// Reads them now, and from now on whenever they may have changed.
    func want() async {
        isWanted = true
        await rereading.again()
    }

    func reread() async {
        open.removeAll { $0.value == nil }
        for album in open { Task { await album.value?.reread() } }
        if isWanted { await rereading.again() }
    }

    func open(_ id: String) throws(Problem) -> OpenAlbum {
        guard let engine = engine() else { throw .Failed(details: "the library is not open") }
        let album = OpenAlbum(id: id, engine: engine)
        open.append(Weak(value: album))
        Task { await album.reread() }
        return album
    }

    func heard(of id: String, _ problem: Problem?) {
        for album in open.compactMap(\.value) where album.id == id { album.heard(problem) }
    }

    private func read() async {
        guard let engine = engine(), let all = try? await blocking({ try engine.albums() }) else { return }
        if all != state.all { state.all = all }
    }
}

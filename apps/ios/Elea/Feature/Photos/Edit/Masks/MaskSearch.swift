import EleaEngine
import Foundation
import Observation

/// Has the server find the subject of a photo or its sky, for a mask of its own or for a further shape of the chosen one.
/// What comes back too late for what it was for is dropped.
@Observable
final class MaskSearch {
    /// What is to come of it.
    struct Wanted: Equatable {
        let new: NewMask
        let sought: Sought
        let joining: MaskJoining?
        /// The chosen mask, and how many there were.
        let index: Int?
        let count: Int
    }

    /// Why nothing came of it.
    enum Notice: Equatable {
        /// The photo has no clear one.
        case none(Wanted)
        case failed(SearchProblem, Wanted)
        /// It was found, but the photo takes no more.
        case full(MaskLimit)
    }

    private(set) var wanted: Wanted?
    private(set) var notice: Notice?
    /// How often somebody came back to the app, and whether they see it.
    @ObservationIgnored private var returns = 0
    @ObservationIgnored private var isSeen = true
    /// Asks again once they do.
    @ObservationIgnored private var isInterrupted = false
    @ObservationIgnored private var search: SubjectSearch?

    @ObservationIgnored private let desk: EditDesk
    @ObservationIgnored private let masking: Masking

    init(_ desk: EditDesk, for masking: Masking) { (self.desk, self.masking) = (desk, masking) }

    /// Whether a mask that is there already looks different without what is looked for.
    var isAwaited: Bool { wanted?.joining != nil }

    /// Adds what is found already, or has the server look for it.
    func add(_ new: NewMask, _ sought: Sought, joining: MaskJoining? = nil) {
        drop()
        let wanted = Wanted(new: new, sought: sought, joining: joining, index: masking.index, count: desk.masks.masks.count)
        if desk.knows(sought, for: joining == nil ? nil : wanted.index) { return end(wanted) }
        self.wanted = wanted
        ask(wanted)
    }

    private func ask(_ wanted: Wanted) {
        let (search, before) = (SubjectSearch(), returns)
        self.search = search
        isInterrupted = false
        Task {
            let finding = await desk.find(wanted.sought, search)
            guard self.search === search else { return }
            switch finding {
            case .found: desk.onceFree { if self.search === search { self.end(wanted) } }
            case .stopped: break
            case .nothingClear: fail(.none(wanted))
            // The system cuts the connection of an app that nobody sees. The server does not begin anew what it is at.
            case .failed(.offline) where returns != before: ask(wanted)
            case .failed(.offline) where !isSeen: isInterrupted = true
            case .failed(let problem): fail(.failed(problem, wanted))
            }
        }
    }

    private func fail(_ notice: Notice) {
        forget()
        self.notice = notice
    }

    private func forget() { (wanted, search, isInterrupted) = (nil, nil, false) }

    private func end(_ wanted: Wanted) {
        let isLost = isLost(wanted)
        forget()
        if isLost { return }
        let limit = desk.limit(for: wanted.sought, in: wanted.joining == nil ? nil : wanted.index)
        if let limit { return notice = .full(limit) }
        masking.add(wanted.new, joining: wanted.joining)
    }

    /// Whether the mask that it is for is no longer the chosen one.
    private func isLost(_ wanted: Wanted) -> Bool {
        wanted.joining != nil && (wanted.index != masking.index || wanted.count != desk.masks.masks.count)
    }

    /// Gives up what is for a mask that is no longer the chosen one.
    func follow() { if let wanted, isLost(wanted) { drop() } }

    /// Gives up what is looked for and says nothing more of what was. Whether there was something.
    @discardableResult
    func drop() -> Bool {
        notice = nil
        let wasSearching = wanted != nil
        search?.stop()
        forget()
        return wasSearching
    }

    func retry() {
        if case .failed(_, let wanted) = notice { add(wanted.new, wanted.sought, joining: wanted.joining) }
    }

    /// Somebody went on without it.
    func hush() { notice = nil }

    func appear() {
        isSeen = true
        returns += 1
        if isInterrupted, let wanted { ask(wanted) }
    }

    func disappear() { isSeen = false }

    /// Waits for what is to be part of the edit. Whether it came, or nobody waits for it.
    func settle() async -> Bool {
        if !isAwaited { return true }
        for await isAwaited in Observations({ self.isAwaited }) where !isAwaited { break }
        return notice == nil
    }
}

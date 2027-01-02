import EleaEngine
import Foundation
import Observation

/// Has the server find the subject of a photo, its sky or its persons, one of whom is chosen then, for a mask of its own or
/// for a further shape of the chosen one. What comes back too late for what it was for is dropped.
@Observable
final class MaskSearch {
    /// What is to come of it.
    struct Wanted: Equatable {
        let sought: Sought
        /// Whether all but that is to be the mask.
        let isAround: Bool
        let joining: MaskJoining?
        /// The chosen mask, and how many there were.
        let index: Int?
        let count: Int
    }

    /// Why nothing came of it.
    enum Notice: Equatable {
        /// The photo has no clear one.
        case none(Wanted)
        /// There is one person only, whom the subject is as well.
        case alone
        case failed(SearchProblem, Wanted)
        /// It was found, but the photo takes no more.
        case full(MaskLimit)
    }

    private(set) var wanted: Wanted?
    private(set) var notice: Notice?
    /// Nil while nobody is to be chosen.
    private(set) var choice: PersonChoice?
    /// How often somebody came back to the app, and whether they see it.
    @ObservationIgnored private var returns = 0
    @ObservationIgnored private var isSeen = true
    /// Asks again once they do.
    @ObservationIgnored private var isInterrupted = false
    @ObservationIgnored private var search: SubjectSearch?

    @ObservationIgnored private let desk: EditDesk
    @ObservationIgnored private let masking: Masking

    init(_ desk: EditDesk, for masking: Masking) { (self.desk, self.masking) = (desk, masking) }

    /// Whether a mask that is there already looks different without what is looked for. Of which person that is to be nobody
    /// said yet.
    var isAwaited: Bool { wanted.map { $0.joining != nil && $0.sought != .person } ?? false }

    /// Whether there is something to give up, which was the last thing somebody did.
    var isOpen: Bool { wanted != nil || choice != nil }

    /// Adds what is found already, or has the server look for it.
    func add(_ sought: Sought, isAround: Bool = false, joining: MaskJoining? = nil) {
        drop()
        let wanted = Wanted(
            sought: sought,
            isAround: isAround,
            joining: joining,
            index: masking.index,
            count: desk.masks.masks.count
        )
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
            case .alone: fail(.alone)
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
        switch wanted.sought {
        case .subject: masking.add(wanted.isAround ? .background : .subject, joining: wanted.joining)
        case .sky: masking.add(wanted.isAround ? .aroundSky : .sky, joining: wanted.joining)
        case .person:
            // A tap on the photo is for that now.
            masking.pickTint(false)
            choice = PersonChoice(of: wanted, on: desk)
        }
    }

    /// Goes on with one of those to choose from.
    func choose(_ person: PersonChoice.Choosable) {
        guard let choice, person.state.isFree else { return }
        self.choice = nil
        let map = person.state.map
        masking.add(choice.wanted.isAround ? .aroundPerson(map: map) : .person(map: map), joining: choice.wanted.joining)
    }

    /// Whether the mask that it is for is no longer the chosen one.
    private func isLost(_ wanted: Wanted) -> Bool {
        wanted.joining != nil && (wanted.index != masking.index || wanted.count != desk.masks.masks.count)
    }

    /// Gives up what is for a mask that is no longer the chosen one.
    func follow() { if let wanted = wanted ?? choice?.wanted, isLost(wanted) { drop() } }

    /// Gives up who is looked for or to be chosen, which only the masks show.
    func dropPersons() { if wanted?.sought == .person || choice != nil { drop() } }

    /// Gives up what is looked for and says nothing more of what was. Whether there was something.
    @discardableResult
    func drop() -> Bool {
        notice = nil
        let wasOpen = isOpen
        search?.stop()
        forget()
        choice = nil
        return wasOpen
    }

    func retry() {
        if case .failed(_, let wanted) = notice { add(wanted.sought, isAround: wanted.isAround, joining: wanted.joining) }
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

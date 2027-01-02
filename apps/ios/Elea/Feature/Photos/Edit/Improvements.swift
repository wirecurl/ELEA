import EleaEngine
import Observation
import UIKit

/// What makes more of a part of a photo at a touch, each as a picture of the photo with it. The sky and then the persons
/// are looked for as soon as the photo is open, of which nobody hears until they choose them. In a photo without anybody it
/// is the subject instead, which takes the server long and is looked for only once it is chosen.
@Observable
final class Improvements {
    enum Part: CaseIterable {
        case photo, sky, somebody

        fileprivate var improved: Improved? {
            switch self {
            case .photo: nil
            case .sky: .sky
            case .somebody: .subject
            }
        }
    }

    /// What is known of a part.
    enum State: Equatable {
        case unasked
        case searching
        /// The photo has no clear one.
        case none
        /// The masks are of as many others as they can be.
        case full
        case failed(SearchProblem)
        case found
    }

    struct Tile: Identifiable {
        /// Nil for the photo without any.
        let improvement: Improvement?
        /// What the photo is with it. Nil while that is not known, or without room for it.
        let stage: ImprovedStage?

        var id: Improvement? { improvement }
    }

    struct Somebody: Identifiable {
        let state: SomebodyState
        /// From left to right as the photo lies; nil for all of them together.
        let letter: String?

        var id: String { state.map }
    }

    private struct Spot: Hashable {
        let part: Part
        let improvement: Improvement?
    }

    private enum Search {
        case running(SubjectSearch)
        case over(State)
    }

    private(set) var tiles: [Tile] = []
    /// What is in the way of some of them.
    private(set) var limit: MaskLimit?
    /// Another number whenever they may be others.
    private(set) var rounds = 0
    private var wanted = Part.photo
    private var places: [Improved: Improvable] = [:]
    private var searches: [Sought: Search] = [:]
    /// Whether the user wants to improve persons or the subject.
    private var isAsked = false
    /// What suits something that was found; empty for what is hardly there.
    private var starts: [String: [ImprovementStart]] = [:]
    private var pictures: [Spot: (stage: ImprovedStage, image: UIImage)] = [:]
    /// Cut-outs of persons, and how the photo lay for them.
    private var cuts: [String: (crop: CropState, image: UIImage)] = [:]
    @ObservationIgnored private var reading: Set<String> = []
    /// Nobody waits for it behind another app, which has no connection for long either.
    @ObservationIgnored private var isSeen = true

    @ObservationIgnored private let desk: EditDesk
    /// How long nothing changes before pictures are made.
    @ObservationIgnored private let rest: Duration

    /// How strong one is where nothing tells how strong it begins.
    private static let middle: UInt8 = 60
    /// What a cut-out of somebody is. With the ring around it, it is as large as a finger needs.
    static let cut = CGSize(width: 40, height: 40)

    init(_ desk: EditDesk, rest: Duration = .milliseconds(150)) {
        (self.desk, self.rest) = (desk, rest)
        look()
    }

    /// Those to choose from; none where there is only the whole photo.
    var parts: [Part] {
        let all = Part.allCases.filter { part in
            switch part {
            case .photo: true
            case .sky: desk.offer(.sky) == .ready
            // Masks tell where somebody is as well.
            case .somebody: desk.offer(.person) == .ready || places[.subject]?.map != nil
            }
        }
        return all.count > 1 ? all : []
    }

    var part: Part { parts.contains(wanted) ? wanted : .photo }

    private func place(of part: Part) -> Improvable? { part.improved.flatMap { places[$0] } }

    /// What is looked for to improve a part; nil for the whole photo.
    func sought(of part: Part) -> Sought? {
        switch part {
        case .photo: nil
        case .sky: .sky
        case .somebody: isOfSubject ? .subject : .person
        }
    }

    private var isNobody: Bool { ended(.person) == State.none }

    private var isOfSubject: Bool { places[.subject].flatMap { $0.map == nil ? nil : !$0.isOfPersons } ?? isNobody }

    func state(of part: Part) -> State {
        guard let place = place(of: part), let sought = sought(of: part) else { return .found }
        if let map = place.map { return starts[map].map { $0.isEmpty ? .none : .found } ?? .searching }
        // Until it is known who is there, nobody can tell what there is no room for.
        if part == .somebody, !isNobody, ended(.person) != .found { return ended(.person) ?? .searching }
        if place.isFull { return .full }
        if sought == .subject, !isAsked { return .unasked }
        return ended(sought) ?? .searching
    }

    /// What came of a search.
    private func ended(_ sought: Sought) -> State? { if case .over(let state) = searches[sought] { state } else { nil } }

    var state: State { state(of: part) }

    /// What the photo has of the part.
    var laid: LaidImprovement? { place(of: part)?.laid }

    /// Whom they can be for; empty without several.
    var choices: [Somebody] {
        let all = place(of: part)?.choices ?? []
        let alone = zip(all.filter { $0.side != nil }, PersonChoice.letters).map { Somebody(state: $0, letter: String($1)) }
        return all.filter { $0.side == nil }.map { Somebody(state: $0, letter: nil) } + alone
    }

    func cut(of somebody: Somebody) -> UIImage? { cuts[somebody.id]?.image }

    /// Why some are not offered, each reason once.
    var unsuited: [Unsuited] {
        known.reduce(into: []) { reasons, start in
            if case .not(let reason) = start.suit, !reasons.contains(reason) { reasons.append(reason) }
        }
    }

    private var known: [ImprovementStart] { place(of: part)?.map.flatMap { starts[$0] } ?? [] }

    /// How strong one begins; nil for what does not suit the photo.
    private func start(of improvement: Improvement) -> UInt8? {
        if case .suits(let strength) = known.first(where: { $0.improvement == improvement })?.suit { strength } else { nil }
    }

    /// The last there is of a tile, also while it is drawn anew.
    func picture(of tile: Tile) -> UIImage? { pictures[Spot(part: part, improvement: tile.improvement)]?.image }

    /// Shows what there is for a part, and looks again for what could not be looked for.
    func open(_ part: Part) {
        wanted = part
        if part == .somebody { isAsked = true }
        let sought: [Sought] =
            switch part {
            case .photo: []
            case .sky: [.sky]
            case .somebody: [.person, .subject]
            }
        for sought in sought { if case .failed = ended(sought) { searches[sought] = nil } }
        follow()
    }

    func retry() { open(part) }

    /// To be told when the edit changed or what it is drawn from.
    func follow() {
        look()
        search(.sky, if: isOpen(.sky))
        // The server is at one of them at a time anyway.
        search(.person, if: isAsked || isRunning(.person) || !isRunning(.sky))
        search(.subject, if: isAsked && isNobody && isOpen(.subject))
        for map in places.values.compactMap(\.map) { read(map) }
        list()
    }

    private func look() { places = [.sky: desk.improvable(.sky), .subject: desk.improvable(.subject)] }

    /// Whether it takes a search to know of one.
    private func isOpen(_ improved: Improved) -> Bool { places[improved].map { $0.map == nil && !$0.isFull } ?? false }

    private func isRunning(_ sought: Sought) -> Bool { if case .running = searches[sought] { true } else { false } }

    private func search(_ sought: Sought, if isWanted: Bool) {
        guard isWanted else { return stop(sought) }
        guard isSeen, searches[sought] == nil, desk.offer(sought) == .ready else { return }
        let search = SubjectSearch()
        searches[sought] = .running(search)
        Task {
            let finding = await desk.find(sought, search)
            guard case .running(let running) = searches[sought], running === search else { return }
            searches[sought] =
                switch finding {
                case .found, .alone: .over(.found)
                case .nothingClear: .over(.none)
                case .stopped: nil
                case .failed(let problem): .over(.failed(problem))
                }
            follow()
        }
    }

    private func read(_ map: String) {
        guard starts[map] == nil, reading.insert(map).inserted else { return }
        Task {
            starts[map] = await desk.starts(of: map)
            reading.remove(map)
            list()
        }
    }

    private func list() {
        (tiles, limit) = ([], nil)
        rounds += 1
        guard let improved = part.improved, let place = places[improved] else { return }
        let improvements = improvementsOf(improved: improved).filter {
            $0 == place.laid?.improvement || state == .searching || start(of: $0) != nil
        }
        if improvements.isEmpty { return }
        tiles = ([nil] + improvements.map(Optional.some)).map { Tile(improvement: $0, stage: stage(with: $0, of: place)) }
    }

    private func stage(with improvement: Improvement?, of place: Improvable) -> ImprovedStage? {
        let strength = improvement == place.laid?.improvement ? place.laid?.strength : improvement.flatMap(start)
        guard let map = place.map, improvement == nil || strength != nil else { return nil }
        switch desk.improving(map, improvement, strength ?? 0) {
        case .stage(let stage): return stage
        case .full(let limit):
            self.limit = limit
            return nil
        case nil: return nil
        }
    }

    /// Makes the pictures of the tiles that do not show the photo as it is by now.
    func draw() async {
        for somebody in choices where somebody.letter != nil && cuts[somebody.id]?.crop != desk.crop {
            let crop = desk.crop
            if let image = await desk.picture(ofPerson: somebody.id, size: Self.cut) { cuts[somebody.id] = (crop, image) }
            if Task.isCancelled { return }
        }
        guard (try? await Task.sleep(for: rest)) != nil else { return }
        let part = part
        for tile in tiles {
            let spot = Spot(part: part, improvement: tile.improvement)
            guard let stage = tile.stage, pictures[spot]?.stage.isSame(other: stage) != true else { continue }
            // Without a picture it can still be chosen.
            if let image = await desk.picture(of: stage) { pictures[spot] = (stage, image) }
            if Task.isCancelled { return }
        }
    }

    /// Has them be for somebody else, the one the photo has as well.
    func choose(_ somebody: Somebody) {
        guard somebody.state.isFree, !somebody.state.isChosen else { return }
        desk.recolour { $0.chooseSomebody(map: somebody.id) }
        desk.letGo()
    }

    /// Has the photo look like that, or no longer if it does.
    func choose(_ tile: Tile) {
        guard let map = place(of: part)?.map, tile.stage != nil else { return }
        let next = tile.improvement == laid?.improvement ? nil : tile.improvement
        if next == nil, laid == nil { return }
        desk.recolour { $0.improve(map: map, improvement: next, strength: next.flatMap(start) ?? 0) }
        desk.letGo()
    }

    /// How strong it is. Without one there is nothing to turn.
    var strength: DialGrip {
        let start = laid.flatMap { start(of: $0.improvement) } ?? Self.middle
        return DialGrip(
            dial: Dial(
                name: .lookStrength,
                value: Double(laid?.strength ?? 0),
                // At 0 nothing would tell any more which one it is.
                range: laid == nil ? 0...100 : 1...100,
                neutral: Double(start)
            ),
            value: { Double(self.laid?.strength ?? 0) },
            onChange: { strength in
                guard let improved = self.part.improved else { return }
                self.desk.recolour { $0.setImprovementStrength(improved: improved, strength: UInt8(min(max(strength, 1), 100))) }
                // A finger that goes on looks at what came of it at once.
                self.look()
            },
            onLetGo: desk.letGo,
            remember: desk.remember
        )
    }

    func appear() {
        isSeen = true
        follow()
    }

    func disappear() {
        isSeen = false
        for sought in Sought.all { stop(sought) }
    }

    private func stop(_ sought: Sought) {
        guard case .running(let search) = searches[sought] else { return }
        search.stop()
        searches[sought] = nil
    }
}

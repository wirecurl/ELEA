import EleaEngine
import Observation
import UIKit

/// What makes more of a part of a photo at a touch, each as a picture of the photo with it. The sky is looked for as soon
/// as the photo is open, of which nobody hears until they choose it.
@Observable
final class Improvements {
    enum Part: CaseIterable {
        case photo, sky
    }

    /// What is known of a part.
    enum State: Equatable {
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

    private struct Spot: Hashable {
        let part: Part
        let improvement: Improvement?
    }

    private enum Search {
        case unasked
        case running(SubjectSearch)
        case over(State)
    }

    private(set) var tiles: [Tile] = []
    /// What is in the way of some of them.
    private(set) var limit: MaskLimit?
    /// Another number whenever they may be others.
    private(set) var rounds = 0
    private var wanted = Part.photo
    private var sky: Improvable
    private var skySearch = Search.unasked
    /// What suits something that was found; empty for what is hardly there.
    private var starts: [String: [ImprovementStart]] = [:]
    private var pictures: [Spot: (stage: ImprovedStage, image: UIImage)] = [:]
    @ObservationIgnored private var reading: Set<String> = []
    /// Nobody waits for it behind another app, which has no connection for long either.
    @ObservationIgnored private var isSeen = true

    @ObservationIgnored private let desk: EditDesk
    /// How long nothing changes before pictures are made.
    @ObservationIgnored private let rest: Duration

    /// How strong one is where nothing tells how strong it begins.
    private static let middle: UInt8 = 60

    init(_ desk: EditDesk, rest: Duration = .milliseconds(150)) {
        (self.desk, self.rest) = (desk, rest)
        sky = desk.improvable(.sky)
    }

    /// Those to choose from; none where there is only the whole photo.
    var parts: [Part] { desk.offer(.sky) == .ready ? Part.allCases : [] }

    var part: Part { parts.contains(wanted) ? wanted : .photo }

    private func place(of part: Part) -> Improvable? {
        switch part {
        case .photo: nil
        case .sky: sky
        }
    }

    func state(of part: Part) -> State {
        guard let place = place(of: part) else { return .found }
        if let map = place.map { return starts[map].map { $0.isEmpty ? .none : .found } ?? .searching }
        if place.isFull { return .full }
        if case .over(let state) = skySearch { return state }
        return .searching
    }

    var state: State { state(of: part) }

    /// What the photo has of the part.
    var laid: LaidImprovement? { place(of: part)?.laid }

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
        if part == .sky, case .over(.failed) = skySearch { skySearch = .unasked }
        follow()
    }

    func retry() { open(part) }

    /// To be told when the edit changed or what it is drawn from.
    func follow() {
        sky = desk.improvable(.sky)
        if sky.map != nil || sky.isFull {
            stop()
        } else if isSeen, case .unasked = skySearch, desk.offer(.sky) == .ready {
            look()
        }
        if let map = sky.map { read(map) }
        list()
    }

    private func look() {
        let search = SubjectSearch()
        skySearch = .running(search)
        Task {
            let finding = await desk.find(.sky, search)
            guard case .running(let running) = skySearch, running === search else { return }
            switch finding {
            case .found: skySearch = .over(.found)
            case .nothingClear, .alone: skySearch = .over(.none)
            case .stopped: skySearch = .unasked
            case .failed(let problem): skySearch = .over(.failed(problem))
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
        guard let place = place(of: part) else { return }
        let improvements = improvementsOf(improved: .sky).filter {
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
                self.desk.recolour { $0.setImprovementStrength(improved: .sky, strength: UInt8(min(max(strength, 1), 100))) }
                // A finger that goes on looks at what came of it at once.
                self.sky = self.desk.improvable(.sky)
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
        stop()
    }

    private func stop() {
        guard case .running(let search) = skySearch else { return }
        search.stop()
        skySearch = .unasked
    }
}

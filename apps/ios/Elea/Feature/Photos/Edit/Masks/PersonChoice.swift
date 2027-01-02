import EleaEngine
import Observation
import UIKit

/// The persons of a photo while one of them is to be chosen for a mask.
@Observable
final class PersonChoice {
    struct Choosable: Identifiable, Equatable {
        let state: PersonState
        /// From left to right as the photo lies.
        let letter: String

        var id: String { state.map }
        var isFree: Bool { state.limit == nil }
    }

    /// What a cut-out of somebody is: upright, as most people are.
    static let cut = CGSize(width: 60, height: 80)
    /// As fine as any screen has it.
    private static let density: CGFloat = 3

    let wanted: MaskSearch.Wanted
    private(set) var persons: [Choosable] = []
    /// Where each of them is in what the crop leaves of the photo, and what they look like.
    private(set) var areas: [String: CGImage] = [:]
    private(set) var pictures: [String: UIImage] = [:]

    @ObservationIgnored private let desk: EditDesk

    init(of wanted: MaskSearch.Wanted, on desk: EditDesk) {
        (self.wanted, self.desk) = (wanted, desk)
        read()
    }

    /// Another number once the photo may lie otherwise.
    var changes: Int { desk.changes }

    /// Why somebody cannot be chosen, which is the same for all of them.
    var limit: MaskLimit? { persons.lazy.compactMap(\.state.limit).first }

    func at(_ place: CGPoint) -> Choosable? {
        let map = desk.person(at: place)
        return persons.first { $0.id == map }
    }

    private func read() {
        let all = desk.persons(for: wanted.joining == nil ? nil : wanted.index)
        persons = zip(all, "ABCDEFGHIJKLMNOPQRSTUVWXYZ").map { Choosable(state: $0, letter: String($1)) }
    }

    /// Has all of it as the photo lies now.
    func follow() async {
        read()
        for person in persons {
            let (area, picture) = await desk.shape(of: person.id, cut: Self.cut, height: Self.cut.height * Self.density)
            if Task.isCancelled { return }
            (areas[person.id], pictures[person.id]) = (area, picture)
        }
    }
}

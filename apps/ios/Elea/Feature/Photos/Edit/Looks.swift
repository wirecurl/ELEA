import EleaEngine
import Observation
import UIKit

/// The looks, presets and the correction that can be laid on a photo, each as a picture of the photo in it. They are fitted
/// to the photo one after the other, and anew once what they are laid on is another.
@Observable
final class Looks {
    /// What one is on the photo.
    struct Fit {
        /// Nil for one that cannot be laid on now.
        let look: FittedLook?
        let tile: UIImage?
        let problem: FitProblem?
        fileprivate let round: Int
    }

    private(set) var offers: [LookOffer] = []
    /// How many presets only a later app knows.
    private(set) var later = 0
    /// What the photo has.
    private(set) var laid: LaidLook?
    /// The photo without any.
    private(set) var plain: UIImage?
    /// The one that is laid on the photo as soon as it is fitted, by its id.
    private(set) var awaited: String?
    private var fits: [String: Fit] = [:]

    /// Told of each change of the edit that is made here.
    @ObservationIgnored var onChange: () -> Void = {}
    /// Whether the edit is to stay as it is for now.
    @ObservationIgnored var isHeld = false

    @ObservationIgnored private let editor: PhotoEditor
    @ObservationIgnored private let session: Session
    @ObservationIgnored private let side: UInt32
    /// Counts what the looks were fitted to.
    @ObservationIgnored private var round = 1
    @ObservationIgnored private var plainRound = 0
    /// Those on the screen, which are fitted in this order.
    @ObservationIgnored private var wanted: [String] = []
    @ObservationIgnored private var strength = 100.0
    @ObservationIgnored private var working: Task<Void, Never>?
    @ObservationIgnored private var isClosed = false

    init(for editor: PhotoEditor, session: Session, side: UInt32) {
        self.editor = editor
        self.session = session
        self.side = side
        laid = editor.look()
    }

    /// The last there is of an offer, also while it is fitted anew.
    subscript(id: String) -> Fit? { fits[id] }

    /// The offer the photo has; nil for none, and for one there is no more.
    var chosen: LookOffer? { offers.first { $0.id == laid?.offer } }

    /// Reads what there is to lay on, which may be another preset under the same id.
    func read() async {
        guard let read = try? await session.lookOffers(), !isClosed else { return }
        guard read.offers != offers || read.later != later else { return }
        offers = read.offers
        later = Int(read.later)
        laid = editor.look()
        fitAnew()
    }

    /// Has these on the screen, for which they are fitted.
    func want(_ id: String) {
        if !wanted.contains(id) { wanted.append(id) }
        work()
    }

    func unwant(_ id: String) { wanted.removeAll { $0 == id } }

    /// To be told when the edit changed elsewhere, such as by undoing.
    func followEdit() {
        laid = editor.look()
        let fitted = fits.values.first { $0.round == round && $0.look != nil }?.look
        if let fitted, editor.fits(look: fitted) { return }
        fitAnew()
    }

    private func fitAnew() {
        round += 1
        work()
    }

    /// Lays so many percent of an offer on the photo in place of what it has, as soon as it is fitted, unless another is
    /// chosen before. None for nil.
    func lay(_ offer: LookOffer?, strength: Double = 100) {
        guard !isHeld else { return }
        awaited = nil
        guard let offer else {
            editor.removeLook()
            return changed()
        }
        self.strength = strength
        awaited = offer.id
        // One that failed is tried again, and so is one that could not be fitted.
        if let fit = fits[offer.id], fit.problem != nil {
            fits[offer.id] = Fit(look: fit.look, tile: fit.tile, problem: fit.problem, round: 0)
        }
        layAwaited()
        work()
    }

    /// Whether the look is fitted to the photo or has its values as they are.
    func setFitted(_ isFitted: Bool) {
        guard !isHeld, let chosen, let laid else { return }
        if isFitted { return lay(chosen, strength: laid.strength) }
        editor.layExactly()
        changed()
        session.notices.tell(String(localized: .lookUnfitted))
    }

    /// In percent. All until `letGo` is undone at once.
    func setStrength(_ strength: Double) {
        guard !isHeld, laid?.isMixable == true, laid?.strength != strength else { return }
        editor.setStrength(strength: strength)
        // The rest of it stays as it is.
        laid?.strength = strength
        onChange()
    }

    func letGo() { editor.letGo() }

    func close() {
        isClosed = true
        working?.cancel()
    }

    private func changed() {
        laid = editor.look()
        onChange()
    }

    private func work() {
        guard working == nil, !isClosed else { return }
        working = Task { [weak self] in
            while !Task.isCancelled, let work = self?.next() { await self?.make(work) }
            self?.working = nil
        }
    }

    private enum Work {
        case plain
        case fit(String)
    }

    private func next() -> Work? {
        if let awaited { return .fit(awaited) }
        if plainRound != round { return .plain }
        return wanted.first { fits[$0]?.round != round }.map(Work.fit)
    }

    private func make(_ work: Work) async {
        let (editor, side, round) = (editor, side, round)
        switch work {
        case .plain:
            let tile = try? await blocking { LoadedPicture(try editor.plainTile(side: side)) }
            if isClosed { return }
            if let tile { plain = tile.image }
            plainRound = round
        case .fit(let id):
            let made = try? await blocking {
                try editor.fit(offer: id, side: side).map { ($0.look, $0.tile.flatMap(LoadedPicture.init), $0.problem) }
            }
            if isClosed { return }
            let (look, tile, problem) = (made ?? nil) ?? (nil, nil, .failed)
            // The picture of before says more than none.
            fits[id] = Fit(look: look, tile: tile?.image ?? fits[id]?.tile, problem: problem, round: round)
            if id == awaited { layAwaited() }
        }
    }

    /// Lays on what was chosen if it is fitted to what the photo is now.
    private func layAwaited() {
        guard let id = awaited, let fit = fits[id], fit.round == round else { return }
        guard let look = fit.look else {
            awaited = nil
            return session.notices.tell(String(localized: fit.problem == .offline ? .lookAway : .problemOther))
        }
        // Something was undone meanwhile.
        guard editor.lay(look: look, strength: strength) else { return round += 1 }
        awaited = nil
        changed()
        if fit.problem != nil { session.notices.tell(String(localized: .lookUnfitted)) }
    }
}

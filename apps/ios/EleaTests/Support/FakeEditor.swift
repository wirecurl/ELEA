import EleaEngine
import Foundation
import Synchronization

@testable import Elea

/// Edits a photo that is none of a library: the core still draws it, but every change comes from the test.
nonisolated final class FakeEditor: PhotoEditor, @unchecked Sendable {
    struct Answers {
        var edit: SampleEdit
        var negative: Negative
        var needsNegative = false
        var widenings: [Widening] = []
        /// The details of the drawings there were, `nil` for those without light and colour.
        var drawn: [Detailing?] = []
        var negatives = 0

        var state = EditState(canUndo: false, canRedo: false, isChanged: false, isWorthSaving: false, isPlain: true, hasColour: false)
        var laid: LaidLook?
        /// What looks are laid on, as a number.
        var ground = 0
        /// Why looks are not fitted, and the ones that cannot even be laid on with their values as they are.
        var fitProblem: FitProblem?
        var away: Set<String> = []
        /// The offers that were fitted, one after the other.
        var fitted: [String] = []
        var strengths: [Double] = []
        var drags = 0
        var amounts: [Amount: Double] = [:]
        /// How the photo lies, and what was done to that, one after the other.
        var crop = SampleSettings(name: "plain", adjustments: "").edit.crop(width: 4000, height: 3000)
        var reshapes: [String] = []
        var levelling = Levelling.changed
        var saves = 0
        var problem: Problem?
        var presets: [String] = []
    }

    /// Holds up each fitting and each saving until it is signalled.
    let gate: DispatchSemaphore?

    private let answers: Mutex<Answers>

    init(
        _ edit: SampleEdit = SampleSettings(name: "plain", adjustments: "").edit,
        on negative: Negative = .of(picture: .scene, isWide: false),
        gate: DispatchSemaphore? = nil
    ) {
        self.gate = gate
        answers = Mutex(Answers(edit: edit, negative: negative))
        super.init(noHandle: NoHandle())
    }

    required init(unsafeFromHandle handle: UInt64) { fatalError("there is nothing behind it") }

    var now: Answers { answers.withLock { $0 } }

    func change(_ change: (inout Answers) -> Void) { answers.withLock { change(&$0) } }

    override func drawing(isFine: Bool) -> Drawing {
        change { $0.drawn.append(isFine ? .fine : .coarse) }
        return drawing(of: now.edit, isFine: isFine)
    }

    override func plainDrawing() -> Drawing {
        change { $0.drawn.append(nil) }
        return drawing(of: SampleSettings(name: "plain", adjustments: "").edit, isFine: true)
    }

    override func negative() -> Negative {
        change {
            $0.negatives += 1
            $0.needsNegative = false
        }
        return now.negative
    }

    override func grain(shape: GrainShape, width: UInt32, height: UInt32) -> Data? { now.edit.grain(width: width, height: height) }

    override func widen() -> Widening {
        answers.withLock { $0.widenings.isEmpty ? .done : $0.widenings.removeFirst() }
    }

    override func state() -> EditState { now.state }
    override func moment() -> EditMoment { FakeMoment(now.amounts, now.crop) }
    override func returnTo(moment: EditMoment) {
        guard let moment = moment as? FakeMoment else { return }
        change {
            $0.amounts = moment.amounts
            $0.crop = moment.crop
            $0.reshapes.append("back")
        }
    }
    override func undo() { change { $0.ground += 1 } }
    override func redo() { change { $0.ground += 1 } }
    override func reset() {
        change {
            $0.ground += 1
            $0.laid = nil
        }
    }
    override func look() -> LaidLook? { now.laid }

    override func fit(offer: String, side: UInt32) throws -> Fitted? {
        gate?.wait()
        let now = now
        change { $0.fitted.append(offer) }
        let look = now.away.contains(offer) ? nil : FakeLook(offer, on: now.ground)
        return Fitted(look: look, tile: look == nil ? nil : .scene, problem: now.fitProblem)
    }

    override func plainTile(side: UInt32) throws -> Picture { .scene }
    override func fits(look: FittedLook) -> Bool { (look as? FakeLook)?.ground == now.ground }

    override func lay(look: FittedLook, strength: Double) -> Bool {
        guard let look = look as? FakeLook, fits(look: look) else { return false }
        change {
            $0.laid = LaidLook(offer: look.offer, name: nil, strength: strength, isMixable: true, isExact: $0.fitProblem != nil)
            $0.state.hasColour = true
            $0.state.isChanged = true
        }
        return true
    }

    override func layExactly() { change { $0.laid?.isExact = true } }
    override func removeLook() { change { $0.laid = nil } }
    override func amount(amount: Amount) -> Double { now.amounts[amount] ?? 0 }
    override func setAmount(amount: Amount, value: Double) {
        change {
            $0.amounts[amount] = value
            $0.ground += 1
        }
    }
    override func letGo() { change { $0.drags += 1 } }

    override func crop() -> CropState { now.crop }
    override func drawsPerspective() -> Bool { true }
    override func takesRatio(ratio: Ratio) -> Bool { ratio != .sixteenToNine }
    override func setRatio(ratio: Ratio) {
        change {
            $0.reshapes.append("\(ratio)")
            $0.crop.ratio = ratio
        }
    }
    override func setUpright(isUpright: Bool) { change { $0.reshapes.append(isUpright ? "upright" : "across") } }
    override func turn(quarters: UInt8) { change { $0.reshapes.append("turn \(quarters)") } }
    override func level() -> Levelling { now.levelling }
    override func mirror() { change { $0.reshapes.append("mirror") } }
    override func grabCrop() { change { $0.reshapes.append("grab") } }
    override func dragCrop(grip: CropGrip, x: Double, y: Double) {
        change {
            $0.reshapes.append("drag \(grip.across) \(grip.down) by \(Int(x.rounded())) \(Int(y.rounded()))")
            if grip.across == 1 { $0.crop.crop.width = 4000 + x }
        }
    }
    override func zoomCrop(factor: Double, x: Double, y: Double) {
        change {
            $0.reshapes.append("zoom \((factor * 100).rounded() / 100) at \(Int(x.rounded())) \(Int(y.rounded()))")
            $0.crop.crop.width /= factor
            $0.crop.crop.height /= factor
        }
    }

    override func setStrength(strength: Double) {
        change {
            $0.strengths.append(strength)
            $0.laid?.strength = strength
        }
    }

    override func save() throws -> Edited {
        gate?.wait()
        if let problem = now.problem { throw problem }
        change { $0.saves += 1 }
        return Edited(count: 1, undo: "the edit")
    }

    override func hasMoreThanExposure() -> Bool { true }
    override func createPreset(name: String, group: String?, isWhole: Bool) throws {
        if let problem = now.problem { throw problem }
        change { $0.presets.append([name, group ?? "-", isWhole ? "whole" : "without exposure"].joined(separator: ", ")) }
    }

    private func drawing(of edit: SampleEdit, isFine: Bool) -> Drawing {
        let (negative, needsNegative) = (now.negative, now.needsNegative)
        let picture = negative.picture()
        let framing = edit.framing(width: picture.width, height: picture.height)
        return Drawing(
            development: negative.developedAs(edit: edit, isFine: isFine),
            framing: framing,
            corners: edit.corners(width: framing.width, height: framing.height),
            grain: edit.grainShape(),
            grainAmount: edit.grainAmount(),
            needsNegative: needsNegative
        )
    }
}

nonisolated private final class FakeLook: FittedLook, @unchecked Sendable {
    let offer: String
    let ground: Int

    init(_ offer: String, on ground: Int) {
        self.offer = offer
        self.ground = ground
        super.init(noHandle: NoHandle())
    }

    required init(unsafeFromHandle handle: UInt64) { fatalError("there is nothing behind it") }
}

nonisolated private final class FakeMoment: EditMoment, @unchecked Sendable {
    let amounts: [Amount: Double]
    let crop: CropState

    init(_ amounts: [Amount: Double], _ crop: CropState) {
        (self.amounts, self.crop) = (amounts, crop)
        super.init(noHandle: NoHandle())
    }

    required init(unsafeFromHandle handle: UInt64) { fatalError("there is nothing behind it") }
}

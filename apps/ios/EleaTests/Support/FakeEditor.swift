import CoreGraphics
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
        var needsRetouch = false
        var widenings: [Widening] = []
        /// What comes of asking for the light behind the photo, and what was done about that.
        var searches: [LightSearch] = []
        var lights: [String] = []
        /// What comes of asking for the file, the last of it again and again; none is without the server.
        var files: [Unedited] = []
        var fileRequests = 0
        var refinement: Refinement?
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
        /// What the server is too old for.
        var undrawn: Set<Amount> = []
        /// The points of the tone curves that are bent.
        var curves: [Channel: [CurvePoint]] = [:]
        /// Where the white balance was taken, and what comes of it.
        var picked: [CGPoint] = []
        var picking = Picking.picked
        /// What colour ranges there are in the photo, and what is held of them: a number and what it was.
        var ranges: [ColourRange] = []
        var aimed: (amount: Amount, from: Double)?
        /// How the photo lies, and what was done to that, one after the other.
        var crop = SampleSettings(name: "plain", adjustments: "").edit.crop(width: 4000, height: 3000)
        var reshapes: [String] = []
        var levelling = Levelling.changed
        var drawsMasks = true
        var masks: [FakeMask] = []
        /// How many there can be.
        var mostMasks = 8
        var drawsShapes = true
        var mostShapes = 8
        var drawsTints = true
        /// Where a mask took its colour; what comes of it is that of the white balance.
        var tinted: [CGPoint] = []
        /// What the server was asked to find, what comes of that one after the other, and what is known since.
        var sought: [Sought] = []
        var findings: [Finding] = []
        var known: [Sought] = []
        var offer = Offer.ready
        /// What the server does not find, whatever it offers else.
        var missing: Set<Sought> = []
        var searchLimit: MaskLimit?
        /// Who is found, and who of them is at any place.
        var persons: [PersonState] = []
        var tapped: String?
        /// What suits what is found, by its map, which is called as what was sought.
        var starts: [String: [ImprovementStart]] = [:]
        var skyIsFull = false
        /// Who of those found can be improved, and whom that was last said of.
        var somebody: [SomebodyState] = []
        var held: String?
        var isMet = false
        var somebodyIsFull = false
        /// Of whom a cut-out was made.
        var cutOuts: [String] = []
        /// What is in the way of any improvement.
        var improvingLimit: MaskLimit?
        var laidImprovements: [Improved: LaidImprovement] = [:]
        /// What was made of the photo, and of what pictures were made.
        var improved: [String] = []
        var tiles: [String] = []
        var takesStroke = true
        var strokes: [String] = []
        var saves = 0
        var problem: Problem?
        var presets: [String] = []
    }

    /// A mask in the middle of what shows: a circle as wide and high as half of that, or a gradient down a half.
    struct FakeMask: Equatable {
        var state: MaskState
        var middle = CGPoint(x: 0.5, y: 0.5)

        init(_ kind: MaskKind, number: UInt32 = 1, shapes: Int = 1) {
            state = MaskState(
                kind: kind,
                number: number,
                isInverted: false,
                shapes: (0..<shapes).map { Self.shape(kind, joining: $0 == 0 ? nil : .add) },
                amounts: [:],
                canCopy: true,
                limit: nil,
                range: nil,
                tint: nil
            )
        }

        static func shape(_ kind: MaskKind, joining: MaskJoining?) -> ShapeState {
            ShapeState(
                kind: kind,
                joining: joining,
                number: nil,
                isAround: false,
                circle: kind == .circle ? MaskCircle(feather: 50, angle: 0) : nil
            )
        }

        func outline(shape: Int) -> MaskOutline? {
            func point(_ across: Double, _ down: Double) -> MaskPoint { MaskPoint(x: middle.x + across, y: middle.y + down) }
            guard shape < state.shapes.count else { return nil }
            switch state.shapes[shape].kind {
            case .circle:
                let edge = (0..<72).map { Double($0) * .pi / 36 }
                return MaskOutline(
                    handles: [
                        MaskHandle(grip: .middle, at: point(0, 0)), MaskHandle(grip: .left, at: point(-0.25, 0)),
                        MaskHandle(grip: .right, at: point(0.25, 0)), MaskHandle(grip: .bottom, at: point(0, 0.25)),
                        MaskHandle(grip: .turn, at: point(0, -0.25)),
                    ],
                    lines: [0.25, 0.125].map { radius in edge.map { point(radius * cos($0), radius * sin($0)) } },
                    isClosed: true
                )
            case .gradient:
                let downs = [0, -0.25, 0.25]
                return MaskOutline(
                    handles: zip([.middle, .from, .to], downs).map { MaskHandle(grip: $0, at: point(0, $1)) },
                    lines: downs.map { [point(-2, $0), point(2, $0)] },
                    isClosed: false
                )
            default: return nil
            }
        }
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
            ($0.needsNegative, $0.needsRetouch) = (false, false)
        }
        return now.negative
    }

    override func retouch() -> Retouch { now.edit.retouch() }

    override func grain(shape: GrainShape, width: UInt32, height: UInt32) -> Data? { now.edit.grain(width: width, height: height) }

    override func widen() -> Widening {
        answers.withLock { $0.widenings.isEmpty ? .done : $0.widenings.removeFirst() }
    }

    override func searchLight() -> LightSearch {
        answers.withLock { $0.searches.isEmpty ? .done : $0.searches.removeFirst() }
    }
    override func startFrom(light: Light) { change { $0.lights.append("start") } }
    override func leaveLight() { change { $0.lights.append("leave") } }

    override func unedited(types: [String]) throws -> Unedited {
        try answers.withLock {
            $0.fileRequests += 1
            guard let first = $0.files.first else { throw Problem.Unreachable }
            if $0.files.count > 1 { $0.files.removeFirst() }
            return first
        }
    }

    override func state() -> EditState { now.state }
    override func moment() -> EditMoment { FakeMoment(now.amounts, now.crop, now.curves, now.masks) }
    override func returnTo(moment: EditMoment) {
        guard let moment = moment as? FakeMoment else { return }
        change {
            $0.amounts = moment.amounts
            $0.crop = moment.crop
            $0.curves = moment.curves
            $0.masks = moment.masks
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
    override func curve(channel: Channel) -> Curve {
        let points = now.points(of: channel)
        let middles = zip(points, points.dropFirst()).map { CurvePoint(from: ($0.from + $1.from) / 2, to: ($0.to + $1.to) / 2) }
        return Curve(points: points, line: (points + middles).sorted { $0.from < $1.from })
    }
    override func addCurvePoint(channel: Channel, at: CurvePoint) -> UInt32? {
        var points = now.points(of: channel)
        guard let index = points.firstIndex(where: { $0.from > at.from }), index > 0 else { return nil }
        points.insert(at.inWholeNumbers, at: index)
        change { $0.curves[channel] = points }
        return UInt32(index)
    }
    override func canSplitCurve(channel: Channel) -> Bool { true }
    override func splitCurve(channel: Channel) -> UInt32? { addCurvePoint(channel: channel, at: CurvePoint(from: 128, to: 128)) }
    /// A point may go anywhere but below 0.
    override func moveCurvePoint(channel: Channel, index: UInt32, to: CurvePoint) {
        var points = now.points(of: channel)
        points[Int(index)] = CurvePoint(from: max(to.from, 0), to: max(to.to, 0)).inWholeNumbers
        change { $0.curves[channel] = points }
    }
    override func removeCurvePoint(channel: Channel, index: UInt32) {
        var points = now.points(of: channel)
        points.remove(at: Int(index))
        change { $0.curves[channel] = points }
    }
    override func pickWhite(x: Double, y: Double) -> Picking {
        change { $0.picked.append(CGPoint(x: x, y: y)) }
        return now.picking
    }
    override func aim(part: ColourPart, x: Double, y: Double) -> [ColourRange] {
        change { now in
            now.aimed = now.ranges.first.map {
                let amount = Amount.range(range: $0, part: part)
                return (amount, now.amounts[amount] ?? 0)
            }
        }
        return now.ranges
    }
    override func moveAimed(by: Double) {
        guard let (amount, from) = now.aimed else { return }
        setAmount(amount: amount, value: min(max((from + by).rounded(), -100), 100))
    }

    override func hasSection(section: EditSection) -> Bool { section == .curves && !now.curves.isEmpty }
    override func resetSection(section: EditSection) { change { $0.curves = [:] } }

    override func letGo() { change { $0.drags += 1 } }

    override func crop() -> CropState { now.crop }
    override func draws(amount: Amount) -> Bool { !now.undrawn.contains(amount) }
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

    override func drawsMasks() -> Bool { now.drawsMasks }
    override func masks() -> MaskList {
        let now = now
        let isFull = now.masks.count >= now.mostMasks
        return MaskList(masks: now.masks.map(state), limit: isFull ? .masks(most: UInt32(now.mostMasks)) : nil)
    }
    private func state(of mask: FakeMask) -> MaskState {
        var (state, most) = (mask.state, now.mostShapes)
        state.limit = state.shapes.count >= most ? .parts(most: UInt32(most)) : nil
        return state
    }
    override func drawsShapes() -> Bool { now.drawsShapes }
    override func addShape(index: UInt32, new: NewMask, joining: MaskJoining) -> UInt32? {
        let count = now.masks[Int(index)].state.shapes.count
        guard count < now.mostShapes else { return nil }
        change { $0.masks[Int(index)].state.shapes.append(FakeMask.shape(new.kind, joining: joining)) }
        return UInt32(count)
    }
    override func joinShape(place: MaskPlace, joining: MaskJoining) { change(place) { $0.joining = joining } }
    override func invertShape(place: MaskPlace) { change(place) { $0.isAround.toggle() } }
    override func removeShape(place: MaskPlace) {
        change { $0.masks[Int(place.mask)].state.shapes.remove(at: Int(place.shape)) }
    }
    private func change(_ place: MaskPlace, _ act: (inout ShapeState) -> Void) {
        change { act(&$0.masks[Int(place.mask)].state.shapes[Int(place.shape)]) }
    }

    /// The masks with what a stroke begins at a place.
    private func begun(at place: MaskPlace, joining: MaskJoining?) -> [FakeMask]? {
        var (masks, mask, shape) = (now.masks, Int(place.mask), Int(place.shape))
        if mask == masks.count, shape == 0 { return masks + [FakeMask(.brush)] }
        guard mask < masks.count, shape <= masks[mask].state.shapes.count else { return nil }
        if shape == masks[mask].state.shapes.count { masks[mask].state.shapes.append(FakeMask.shape(.brush, joining: joining)) }
        return masks
    }
    override func begunMask(place: MaskPlace, joining: MaskJoining?) -> MaskState? {
        begun(at: place, joining: joining).map { $0[Int(place.mask)].state }
    }
    override func takesStroke(place: MaskPlace) -> Bool { now.takesStroke }
    override func brushRadius(brush: MaskBrush, x: Double, y: Double, width: Double) -> Double { brush.size }
    override func beginStroke(place: MaskPlace, joining: MaskJoining?, brush: MaskBrush, x: Double, y: Double, width: Double) -> Painting {
        FakePainting(place, joining, brush, from: CGPoint(x: x, y: y))
    }
    override func keepStroke(painting: Painting) -> Bool {
        guard let painting = painting as? FakePainting, let masks = begun(at: painting.place, joining: painting.joining) else {
            return false
        }
        change {
            $0.masks = masks
            $0.strokes.append(painting.told)
        }
        return true
    }
    override func paintedArea(painting: Painting) -> MaskArea? { MaskArea(width: 2, height: 1, bytes: Data([0, 200])) }
    override func addMask(new: NewMask) -> UInt32? { add(FakeMask(new.kind)) }
    override func copyMask(index: UInt32) -> UInt32? { add(now.masks[Int(index)]) }
    private func add(_ mask: FakeMask) -> UInt32? {
        guard now.masks.count < now.mostMasks else { return nil }
        change { $0.masks.append(mask) }
        return UInt32(now.masks.count - 1)
    }
    override func removeMask(index: UInt32) { change { $0.masks.remove(at: Int(index)) } }
    override func invertMask(index: UInt32) { change { $0.masks[Int(index)].state.isInverted.toggle() } }
    override func setMaskAmount(index: UInt32, amount: Amount, value: Double) {
        change { $0.masks[Int(index)].state.amounts[amount] = value }
    }
    override func offer(sought: Sought) -> Offer { now.missing.contains(sought) ? .none : now.offer }
    override func knows(sought: Sought, index: UInt32?) -> Bool { now.known.contains(sought) }
    override func limitFor(sought: Sought, index: UInt32?) -> MaskLimit? { now.searchLimit }
    override func find(sought: Sought, search: SubjectSearch) -> Finding {
        gate?.wait()
        return answers.withLock {
            $0.sought.append(sought)
            let finding = $0.findings.isEmpty ? .found : $0.findings.removeFirst()
            if finding == .found { $0.known.append(sought) }
            if sought == .person, finding == .found || finding == .alone { $0.isMet = true }
            return finding
        }
    }
    override func persons(index: UInt32?) -> [PersonState] { now.persons }
    override func personAt(x: Double, y: Double) -> String? { now.tapped }
    override func personArea(map: String) -> MaskArea? { MaskArea(width: 2, height: 1, bytes: Data([0, 200])) }
    override func personPicture(map: String, aspect: Double, height: UInt32) -> Picture? {
        change { $0.cutOuts.append(map) }
        return .scene
    }
    override func improvable(improved: Improved) -> Improvable {
        let (now, laid) = (now, now.laidImprovements[improved])
        if improved == .sky {
            let map = now.known.contains(.sky) && !now.skyIsFull ? "sky" : nil
            return Improvable(map: map, isOfPersons: false, isFull: now.skyIsFull, laid: laid, choices: [])
        }
        let found = now.isMet ? now.somebody : []
        let person = now.held ?? found.first(where: \.isFree)?.map
        let choices = found.map { SomebodyState(map: $0.map, side: $0.side, isFree: $0.isFree, isChosen: $0.map == person) }
        return Improvable(
            map: person ?? (now.known.contains(.subject) ? "subject" : nil),
            isOfPersons: person != nil,
            isFull: now.somebodyIsFull,
            laid: laid,
            choices: choices.count > 1 ? choices : []
        )
    }
    override func chooseSomebody(map: String) {
        change {
            $0.held = map
            if let laid = $0.laidImprovements[.subject] { $0.improved.append("\(laid.improvement) \(laid.strength) of \(map)") }
        }
    }
    override func improvementStarts(map: String) -> [ImprovementStart]? { now.starts[map] }
    override func improving(map: String, improvement: Improvement?, strength: UInt8) -> Improving? {
        if let limit = now.improvingLimit, improvement != nil { return .full(limit: limit) }
        return .stage(stage: FakeStage("\(told(improvement)) \(strength)", on: now.ground))
    }
    override func improvedTile(stage: ImprovedStage, side: UInt32) throws -> Picture {
        if let stage = stage as? FakeStage { change { $0.tiles.append(stage.name) } }
        return .scene
    }
    override func improve(map: String, improvement: Improvement?, strength: UInt8) {
        change {
            $0.improved.append(improvement.map { "\($0) \(strength)" } ?? "none")
            $0.laidImprovements[map == "sky" ? .sky : .subject] = improvement.map {
                LaidImprovement(improvement: $0, strength: strength, mask: 0)
            }
        }
    }
    override func setImprovementStrength(improved: Improved, strength: UInt8) {
        change { $0.laidImprovements[improved]?.strength = strength }
    }
    private func told(_ improvement: Improvement?) -> String { improvement.map { "\($0)" } ?? "none" }
    override func drawsTints() -> Bool { now.drawsTints }
    override func setMaskRange(index: UInt32, low: Double, high: Double) {
        change {
            let isInverted = $0.masks[Int(index)].state.range?.isInverted ?? false
            $0.masks[Int(index)].state.range = MaskRange(low: low, high: high, isInverted: isInverted)
        }
    }
    override func invertMaskRange(index: UInt32) { change { $0.masks[Int(index)].state.range?.isInverted.toggle() } }
    override func clearMaskRange(index: UInt32) { change { $0.masks[Int(index)].state.range = nil } }
    override func pickMaskTint(index: UInt32, x: Double, y: Double) -> Picking {
        change {
            $0.tinted.append(CGPoint(x: x, y: y))
            guard $0.picking == .picked else { return }
            $0.masks[Int(index)].state.tint = MaskTint(red: 200, green: 60, blue: 50, tolerance: 30, isInverted: false)
        }
        return now.picking
    }
    override func setMaskTolerance(index: UInt32, tolerance: Double) {
        change { $0.masks[Int(index)].state.tint?.tolerance = tolerance }
    }
    override func invertMaskTint(index: UInt32) { change { $0.masks[Int(index)].state.tint?.isInverted.toggle() } }
    override func clearMaskTint(index: UInt32) { change { $0.masks[Int(index)].state.tint = nil } }
    override func setMaskFeather(place: MaskPlace, feather: Double) { change(place) { $0.circle?.feather = feather } }
    override func maskOutline(place: MaskPlace) -> MaskOutline? { now.masks[Int(place.mask)].outline(shape: Int(place.shape)) }
    override func dragMask(place: MaskPlace, grip: MaskGrip, x: Double, y: Double) {
        change {
            $0.reshapes.append("\(grip) to \((x * 100).rounded() / 100) \((y * 100).rounded() / 100)")
            if grip == .middle { $0.masks[Int(place.mask)].middle = CGPoint(x: x, y: y) }
        }
    }
    override func turnMask(place: MaskPlace, degrees: Double) { change(place) { $0.circle?.angle += degrees } }
    override func maskArea(index: UInt32) -> MaskArea? {
        gate?.wait()
        return MaskArea(width: 2, height: 1, bytes: Data([0, UInt8(index) + 1]))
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
        let now = now
        let negative = now.negative
        let picture = negative.picture()
        let framing = edit.framing(width: picture.width, height: picture.height)
        return Drawing(
            development: negative.developedAs(edit: edit, isFine: isFine),
            framing: framing,
            corners: edit.corners(width: framing.width, height: framing.height),
            grain: edit.grainShape(),
            grainAmount: edit.grainAmount(),
            sensor: negative.sensor(),
            needsNegative: now.needsNegative,
            needsRetouch: now.needsRetouch,
            refinement: now.refinement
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

nonisolated private final class FakeStage: ImprovedStage, @unchecked Sendable {
    let name: String
    private let ground: Int

    init(_ name: String, on ground: Int) {
        (self.name, self.ground) = (name, ground)
        super.init(noHandle: NoHandle())
    }

    required init(unsafeFromHandle handle: UInt64) { fatalError("there is nothing behind it") }

    override func isSame(other: ImprovedStage) -> Bool {
        (other as? FakeStage).map { $0.name == name && $0.ground == ground } ?? false
    }
}

nonisolated final class FakeLight: Light, @unchecked Sendable {
    init() { super.init(noHandle: NoHandle()) }

    required init(unsafeFromHandle handle: UInt64) { fatalError("there is nothing behind it") }
}

nonisolated private final class FakePainting: Painting, @unchecked Sendable {
    let place: MaskPlace
    let joining: MaskJoining?
    private let brush: MaskBrush
    private let path: Mutex<[CGPoint]>

    init(_ place: MaskPlace, _ joining: MaskJoining?, _ brush: MaskBrush, from start: CGPoint) {
        (self.place, self.joining, self.brush) = (place, joining, brush)
        path = Mutex([start])
        super.init(noHandle: NoHandle())
    }

    required init(unsafeFromHandle handle: UInt64) { fatalError("there is nothing behind it") }

    override func goTo(x: Double, y: Double) { path.withLock { $0.append(CGPoint(x: x, y: y)) } }
    override func radiusAt(x: Double, y: Double, width: Double) -> Double { brush.size }

    /// Where it is and led along, in hundredths.
    var told: String {
        let way = path.withLock { $0.map { "\(Int(($0.x * 100).rounded())),\(Int(($0.y * 100).rounded()))" } }.joined(separator: " ")
        return "\(brush.erases ? "erase" : "paint") \(place.mask).\(place.shape): \(way)"
    }
}

nonisolated private final class FakeMoment: EditMoment, @unchecked Sendable {
    let amounts: [Amount: Double]
    let crop: CropState
    let curves: [Channel: [CurvePoint]]
    let masks: [FakeEditor.FakeMask]

    init(_ amounts: [Amount: Double], _ crop: CropState, _ curves: [Channel: [CurvePoint]], _ masks: [FakeEditor.FakeMask]) {
        (self.amounts, self.crop, self.curves, self.masks) = (amounts, crop, curves, masks)
        super.init(noHandle: NoHandle())
    }

    required init(unsafeFromHandle handle: UInt64) { fatalError("there is nothing behind it") }
}

nonisolated extension FakeEditor.Answers {
    fileprivate func points(of channel: Channel) -> [CurvePoint] {
        curves[channel] ?? [CurvePoint(from: 0, to: 0), CurvePoint(from: 255, to: 255)]
    }
}

nonisolated extension CurvePoint {
    fileprivate var inWholeNumbers: CurvePoint { CurvePoint(from: from.rounded(), to: to.rounded()) }
}

nonisolated extension NewMask {
    fileprivate var kind: MaskKind {
        switch self {
        case .gradient: .gradient
        case .circle: .circle
        case .subject: .subject
        case .background: .background
        case .sky: .sky
        case .aroundSky: .aroundSky
        case .person: .person
        case .aroundPerson: .aroundPerson
        }
    }
}

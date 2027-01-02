import CoreGraphics
import EleaEngine
import Foundation
import Observation

/// What there is to a mask that a slider changes.
nonisolated enum MaskPart: Hashable {
    /// How bright the photo is where it is.
    case range
    /// How different from its colour others may be.
    case tolerance
    /// How softly its circle ends.
    case feather
    case amount(Amount)

    static let amounts = maskAmounts().map(Self.amount)
}

/// What an editor does with the masks of its photo: which one is chosen and what of it, and what shows of where it is.
@Observable
final class Masking {
    /// How softly a circle ends at first.
    private static let soft = 50.0
    private static let middleSize = 50.0

    private enum Change {
        /// Where the mask is.
        case place
        case colour
    }

    /// Where a mask is to show, as the edit has it after so many changes and with so much of a stroke.
    struct Wish: Equatable {
        let index: Int
        let changes: Int
        let painted: Int
    }

    private struct Choice {
        var mask = 0
        var shape = 0
        /// Whether the next stroke begins another mask, or a shape that joins as said.
        var begins = false
        /// How a shape joins the others that a stroke begins, or began; nil when that is a mask.
        var joining: MaskJoining?
        var paints = false
    }

    private var choice = Choice() {
        didSet { pickTint(false) }
    }
    private var wantedPart = MaskPart.amount(.exposure)
    /// Whether somebody wants to see where the chosen one is.
    private(set) var showsArea = false
    /// What a finger just changes of it.
    private var changing: Change?
    /// Where the chosen one is in what the crop leaves of the photo; nil while that is not to be seen.
    private(set) var area: CGImage?
    private(set) var brush = MaskBrush(size: Masking.middleSize, softness: Masking.soft, erases: false)
    /// Whether how large or soft it is just changes, which has to be seen on the photo.
    private(set) var isSizing = false
    /// What a finger paints.
    private(set) var painted: Painted?
    /// Whether a tap on the photo picks the colour that the chosen one is left in, and why nothing came of the last one.
    private(set) var picksTint = false
    private var unpicked: Picking?

    @ObservationIgnored private let desk: EditDesk
    @ObservationIgnored private var wish: Wish?
    @ObservationIgnored private var following: Task<Void, Never>?

    init(_ desk: EditDesk) { self.desk = desk }

    private var made: [MaskState] { desk.masks.masks }

    /// Whether the next stroke begins a mask, as it does again when the first one was undone.
    private var beginsMask: Bool {
        desk.masks.limit == nil && ((choice.begins && choice.joining == nil) || (choice.paints && choice.mask >= made.count))
    }

    /// How the shape joins the others that the next stroke begins, as it does again when the first one was undone.
    private var joins: MaskJoining? {
        guard choice.mask < made.count, made[choice.mask].limit == nil else { return nil }
        let isGone = choice.paints && choice.shape >= made[choice.mask].shapes.count
        return choice.begins || isGone ? choice.joining : nil
    }

    /// Which mask is chosen, the one after the last while a stroke is to begin that; nil without any. One that is gone leaves
    /// it to the last.
    var index: Int? {
        if beginsMask { return made.count }
        return made.isEmpty ? nil : min(choice.mask, made.count - 1)
    }

    /// Nil also while it has yet to begin.
    var mask: MaskState? { index.flatMap { $0 < made.count ? made[$0] : nil } }

    /// Which of its shapes is chosen, the one after the last while a stroke is to begin that.
    var shape: Int {
        guard let mask else { return 0 }
        return joins == nil ? min(choice.shape, mask.shapes.count - 1) : mask.shapes.count
    }

    /// Nil while it has yet to begin.
    var alone: ShapeState? {
        guard let mask, shape < mask.shapes.count else { return nil }
        return mask.shapes[shape]
    }

    private var place: MaskPlace { MaskPlace(mask: UInt32(index ?? 0), shape: UInt32(shape)) }

    /// The masks, also with what is to begin.
    var all: [MaskState] {
        guard beginsMask || joins != nil, let index, let begun = desk.begun(at: place, joining: joins) else { return made }
        return Array(made.prefix(index)) + [begun] + made.dropFirst(index + 1)
    }

    /// Those of the chosen mask, also with the one that is to begin.
    var shapes: [ShapeState] {
        let all = all
        return index.map { all[$0].shapes } ?? []
    }

    /// Whether a finger paints.
    var paints: Bool { beginsMask || joins != nil || (choice.paints && mask != nil) }
    /// Whether a further stroke fits.
    var takesStroke: Bool { desk.takesStroke(at: place) }

    var parts: [MaskPart] {
        [.range] + (mask?.tint == nil ? [] : [.tolerance]) + (alone?.circle == nil ? [] : [.feather]) + MaskPart.amounts
    }
    var part: MaskPart { parts.contains(wantedPart) ? wantedPart : .amount(.exposure) }

    /// Whether its lines show. They would be in the way of what light and colour do, and of the brush.
    var showsLines: Bool { mask != nil && !paints && changing != .colour && !desk.preview.isPlain }

    /// The chosen shape in what the crop leaves of the photo, which has handles, and the others of its mask.
    var outline: MaskOutline? { alone == nil ? nil : desk.outline(at: place) }
    var otherOutlines: [MaskOutline] {
        guard let mask else { return [] }
        return mask.shapes.indices.filter { $0 != shape }
            .compactMap { desk.outline(at: MaskPlace(mask: place.mask, shape: UInt32($0))) }
    }

    /// Where it is shows on request, and while that changes.
    var wished: Wish? {
        guard let index, mask != nil || painted != nil, !desk.preview.isPlain else { return nil }
        guard showsArea || painted != nil || changing == .place else { return nil }
        return Wish(index: index, changes: desk.changes, painted: painted?.steps ?? 0)
    }

    func choose(_ index: Int) { if index != self.index { choice = Choice(mask: index) } }
    func choose(shape: Int) {
        if let index, shape != self.shape { choice = Choice(mask: index, shape: shape) }
    }
    func choose(_ part: MaskPart) {
        wantedPart = part
        pickTint(false)
    }
    func showArea(_ isShown: Bool) { showsArea = isShown }

    /// What a swipe over the photo turns.
    var grip: DialGrip? { mask == nil || paints ? nil : grip(of: part) }

    /// Nil for what is no single number.
    func grip(of part: MaskPart) -> DialGrip? {
        switch part {
        case .range: return nil
        case .tolerance:
            return grip(
                Dial(name: .editMaskTolerance, value: value(of: part), range: 0...100, neutral: usualTolerance()),
                of: part,
                changing: .place
            ) { $0.setMaskTolerance(index: $1.mask, tolerance: $2) }
        case .feather:
            return grip(
                Dial(name: .editMaskFeather, value: value(of: part), range: 0...100, neutral: Self.soft),
                of: part,
                changing: .place
            ) { $0.setMaskFeather(place: $1, feather: $2) }
        case .amount(let amount):
            return grip(amount.dial(at: value(of: part)), of: part, changing: .colour) {
                $0.setMaskAmount(index: $1.mask, amount: amount, value: $2)
            }
        }
    }

    private func grip(
        _ dial: Dial,
        of part: MaskPart,
        changing change: Change,
        _ set: @escaping (PhotoEditor, MaskPlace, Double) -> Void
    ) -> DialGrip {
        DialGrip(
            dial: dial,
            value: { self.value(of: part) },
            onChange: { value in
                // Under the red of the area nobody would see what light and colour do.
                if change == .colour { self.showsArea = false }
                self.change(change) { set($0, $1, value) }
            },
            onLetGo: letGo,
            remember: remember
        )
    }

    private func value(of part: MaskPart) -> Double {
        switch part {
        case .range: 0
        case .tolerance: mask?.tint?.tolerance ?? usualTolerance()
        case .feather: alone?.circle?.feather ?? Self.soft
        case .amount(let amount): mask?.amounts[amount] ?? 0
        }
    }

    /// How bright the photo is where the chosen one is.
    var range: RangeGrip {
        RangeGrip(
            range: mask?.range,
            onChange: { low, high in self.change(.place) { $0.setMaskRange(index: $1.mask, low: low, high: high) } },
            onLetGo: letGo,
            onClear: { self.step { $0.clearMaskRange(index: $1.mask) } }
        )
    }

    func invertRange() { step { $0.invertMaskRange(index: $1.mask) } }
    func invertTint() { step { $0.invertMaskTint(index: $1.mask) } }

    /// Leaves it whatever colour the photo has.
    func clearTint() {
        step { $0.clearMaskTint(index: $1.mask) }
        choose(.range)
    }

    func pickTint(_ isOn: Bool) { (picksTint, unpicked) = (isOn && mask != nil, nil) }

    /// Leaves it only where the photo has the colour of a place in what the crop leaves of it, and shows where that is.
    func pickTint(at place: CGPoint) {
        guard let index, mask != nil else { return }
        let came = desk.pickTint(of: index, at: place)
        guard came == .picked else { return unpicked = came }
        choose(.tolerance)
        showsArea = true
    }

    /// What to do on the photo, or what came of it.
    var told: String? { picksTint ? String(localized: unpicked?.told ?? .editMaskTintAbout) : nil }

    /// Adds a mask that changes nothing yet, or a shape to the chosen one, and shows where it is.
    func add(_ new: NewMask, joining: MaskJoining? = nil) {
        guard let joining else {
            return add {
                $0.addMask(new: new)
            } then: {
                Choice(mask: $0)
            }
        }
        guard let index, mask != nil else { return }
        add {
            $0.addShape(index: UInt32(index), new: new, joining: joining)
        } then: {
            Choice(mask: index, shape: $0)
        }
    }

    func duplicate() {
        if let index, mask != nil {
            add {
                $0.copyMask(index: UInt32(index))
            } then: {
                Choice(mask: $0)
            }
        }
    }

    private func add(_ act: (PhotoEditor) -> UInt32?, then chosen: (Int) -> Choice) {
        var added: UInt32?
        desk.recolour { added = act($0) }
        desk.letGo()
        guard let added else { return }
        (choice, showsArea) = (chosen(Int(added)), true)
    }

    func invert() { step { $0.invertMask(index: $1.mask) } }
    func invertShape() { step { $0.invertShape(place: $1) } }
    /// Has the chosen shape do something else to those before it.
    func join(_ joining: MaskJoining) { step { $0.joinShape(place: $1, joining: joining) } }

    func remove() {
        guard let index, mask != nil else { return }
        step { $0.removeMask(index: $1.mask) }
        choice = Choice(mask: max(index - 1, 0))
    }

    /// Takes a further shape from its mask.
    func removeShape() {
        let gone = shape
        guard let index, alone != nil, gone > 0 else { return }
        step { $0.removeShape(place: $1) }
        choice = Choice(mask: index, shape: gone - 1)
    }

    /// Has the next stroke begin a mask, or a shape of the chosen one.
    func beginPainting(joining: MaskJoining? = nil) {
        guard joining == nil || mask != nil else { return }
        choice = Choice(mask: index ?? 0, shape: shape, begins: true, joining: joining)
        (brush.erases, showsArea) = (false, true)
    }

    /// Whether a finger paints in the chosen shape.
    func paint(_ isOn: Bool) {
        guard let index, let mask else { return }
        choice = Choice(mask: index, shape: min(shape, mask.shapes.count - 1), paints: isOn)
        if isOn { showsArea = true }
    }

    func erase(_ isOn: Bool) { brush.erases = isOn }

    var size: DialGrip {
        grip(Dial(name: .editBrushSize, value: brush.size, range: 1...100, neutral: Self.middleSize), of: \.size)
    }
    var softness: DialGrip {
        grip(Dial(name: .editMaskFeather, value: brush.softness, range: 0...100, neutral: Self.soft), of: \.softness)
    }

    /// Changes the brush, which is no step of the edit.
    private func grip(_ dial: Dial, of number: WritableKeyPath<MaskBrush, Double>) -> DialGrip {
        DialGrip(
            dial: dial,
            value: { self.brush[keyPath: number] },
            onChange: { value in
                self.brush[keyPath: number] = value
                self.isSizing = true
            },
            onLetGo: { self.isSizing = false },
            remember: {
                let before = self.brush[keyPath: number]
                return {
                    self.brush[keyPath: number] = before
                    self.isSizing = false
                }
            }
        )
    }

    /// How far the brush reaches on the stage around a point of it, where the photo is at `photo`.
    func reach(at point: CGPoint, in photo: CGRect) -> CGFloat { desk.reach(of: brush, at: photo.part(of: point), width: photo.width) }

    /// What a finger that landed at a point of the stage paints; nil where there is no room for it.
    func stroke(at point: CGPoint, in photo: CGRect) -> PaintStroke? {
        guard takesStroke else { return nil }
        let painting = desk.beginStroke(at: place, joining: joins, with: brush, from: photo.part(of: point), width: photo.width)
        return PaintStroke(self, painting, to: place, in: photo)
    }

    func show(_ painted: Painted?) { self.painted = painted }

    /// Goes on in the shape that the stroke is of now.
    func keep(_ painting: Painting, to place: MaskPlace) {
        painted = nil
        var isKept = false
        desk.recolour { isKept = $0.keepStroke(painting: painting) }
        desk.letGo()
        guard isKept else { return }
        choice = Choice(mask: Int(place.mask), shape: Int(place.shape), joining: choice.joining, paints: true)
    }

    /// Moves a handle to a place in what the crop leaves of the photo, until `letGo` in one step.
    func drag(_ grip: MaskGrip, to place: CGPoint) {
        change(.place) { $0.dragMask(place: $1, grip: grip, x: place.x, y: place.y) }
    }

    func turn(by degrees: Double) { step { $0.turnMask(place: $1, degrees: degrees) } }

    /// The end of a drag.
    func letGo() {
        changing = nil
        desk.letGo()
    }

    func remember() -> () -> Void {
        let takeBack = desk.remember()
        return {
            self.changing = nil
            takeBack()
        }
    }

    private func step(_ act: (PhotoEditor, MaskPlace) -> Void) {
        guard alone != nil else { return }
        let place = place
        desk.recolour { act($0, place) }
        desk.letGo()
    }

    private func change(_ change: Change, _ act: (PhotoEditor, MaskPlace) -> Void) {
        guard alone != nil, !desk.isSaving else { return }
        let place = place
        changing = change
        desk.recolour { act($0, place) }
    }

    /// To be told of every other wish. What changes again before its picture is made gets none.
    func follow(_ wish: Wish?) {
        self.wish = wish
        guard wish != nil else { return area = nil }
        guard following == nil else { return }
        following = Task { [weak self] in await self?.follow() }
    }

    private func follow() async {
        var made: Wish?
        while let wish, wish != made {
            let found = if let painted { await desk.area(with: painted.painting) } else { await desk.area(of: wish.index) }
            made = wish
            if self.wish != nil { area = found.flatMap(CGImage.covering) }
        }
        following = nil
    }
}

nonisolated extension CGImage {
    /// As much of any colour as there is of a mask.
    static func covering(_ area: MaskArea) -> CGImage? {
        let (width, height) = (Int(area.width), Int(area.height))
        guard width > 0, area.bytes.count == width * height else { return nil }
        let context = CGContext(
            data: nil,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: width,
            space: CGColorSpaceCreateDeviceGray(),
            bitmapInfo: CGImageAlphaInfo.alphaOnly.rawValue
        )
        guard let context, let pixels = context.data else { return nil }
        area.bytes.copyBytes(to: UnsafeMutableRawBufferPointer(start: pixels, count: area.bytes.count))
        return context.makeImage()
    }
}

/// Moves what a finger holds of a mask along with it, all of it in one step.
final class MaskStroke: Stroke {
    private let masking: Masking
    private let held: MaskShape.Held
    /// Of the photo on the stage.
    private let place: CGRect
    private var takeBack: () -> Void = {}
    private var start = CGPoint.zero
    private var last: MaskOutline?

    init(_ masking: Masking, _ held: MaskShape.Held, in place: CGRect) {
        (self.masking, self.held, self.place) = (masking, held, place)
    }

    func begin(at point: CGPoint) {
        (start, last) = (point, masking.outline)
        takeBack = masking.remember()
    }

    func move(to point: CGPoint, isSure: Bool) {
        // Another finger can undo what it drags meanwhile.
        guard masking.outline == last else { return }
        let to = CGPoint(x: held.point.x + point.x - start.x, y: held.point.y + point.y - start.y)
        masking.drag(held.grip, to: place.part(of: to))
        last = masking.outline
    }

    func end() { masking.letGo() }

    func cancel() { takeBack() }
}

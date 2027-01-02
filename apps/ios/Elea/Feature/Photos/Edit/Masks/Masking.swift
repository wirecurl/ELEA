import CoreGraphics
import EleaEngine
import Foundation
import Observation

/// What there is to a mask that a slider changes.
nonisolated enum MaskPart: Hashable {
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

    private enum Change {
        /// Where the mask is.
        case place
        case colour
    }

    /// Where a mask is to show, as the edit has it after so many changes.
    struct Wish: Equatable {
        let index: Int
        let changes: Int
    }

    private var chosen = 0
    private var wantedPart = MaskPart.amount(.exposure)
    /// Whether somebody wants to see where the chosen one is.
    private(set) var showsArea = false
    /// What a finger just changes of it.
    private var changing: Change?
    /// Where the chosen one is in what the crop leaves of the photo; nil while that is not to be seen.
    private(set) var area: CGImage?

    @ObservationIgnored private let desk: EditDesk
    @ObservationIgnored private var wish: Wish?
    @ObservationIgnored private var following: Task<Void, Never>?

    init(_ desk: EditDesk) { self.desk = desk }

    var all: [MaskState] { desk.masks.masks }
    /// Nil without any. One that is gone leaves it to the last.
    var index: Int? { all.isEmpty ? nil : min(chosen, all.count - 1) }
    var mask: MaskState? { index.map { all[$0] } }

    var parts: [MaskPart] { (mask?.circle == nil ? [] : [.feather]) + MaskPart.amounts }
    var part: MaskPart { parts.contains(wantedPart) ? wantedPart : .amount(.exposure) }

    /// Whether its lines show. They would be in the way of what light and colour do.
    var showsLines: Bool { mask != nil && changing != .colour && !desk.preview.isPlain }

    /// The shapes of the chosen one in what the crop leaves of the photo. The first has handles.
    var outline: MaskOutline? { index.flatMap { desk.outline(of: $0, shape: 0) } }
    var otherOutlines: [MaskOutline] {
        guard let index, let mask else { return [] }
        return (1..<max(Int(mask.shapes), 1)).compactMap { desk.outline(of: index, shape: $0) }
    }

    /// Where it is shows on request, and while that changes.
    var wished: Wish? {
        guard let index, showsArea || changing == .place, !desk.preview.isPlain else { return nil }
        return Wish(index: index, changes: desk.changes)
    }

    func choose(_ index: Int) { chosen = index }
    func choose(_ part: MaskPart) { wantedPart = part }
    func showArea(_ isShown: Bool) { showsArea = isShown }

    /// What a swipe over the photo turns.
    var grip: DialGrip? { mask == nil ? nil : grip(of: part) }

    func grip(of part: MaskPart) -> DialGrip {
        switch part {
        case .feather:
            return grip(
                Dial(name: .editMaskFeather, value: value(of: part), range: 0...100, neutral: Self.soft),
                of: part,
                changing: .place
            ) { $0.setMaskFeather(index: $1, feather: $2) }
        case .amount(let amount):
            return grip(amount.dial(at: value(of: part)), of: part, changing: .colour) {
                $0.setMaskAmount(index: $1, amount: amount, value: $2)
            }
        }
    }

    private func grip(
        _ dial: Dial,
        of part: MaskPart,
        changing change: Change,
        _ set: @escaping (PhotoEditor, UInt32, Double) -> Void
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
        case .feather: mask?.circle?.feather ?? Self.soft
        case .amount(let amount): mask?.amounts[amount] ?? 0
        }
    }

    /// Adds a mask that changes nothing yet, and shows where it is.
    func add(_ new: NewMask) { add { $0.addMask(new: new) } }

    func duplicate() {
        if let index { add { $0.copyMask(index: UInt32(index)) } }
    }

    private func add(_ act: (PhotoEditor) -> UInt32?) {
        var added: UInt32?
        desk.recolour { added = act($0) }
        desk.letGo()
        guard let added else { return }
        (chosen, showsArea) = (Int(added), true)
    }

    func invert() { step { $0.invertMask(index: $1) } }

    func remove() {
        guard let index else { return }
        step { $0.removeMask(index: $1) }
        chosen = max(index - 1, 0)
    }

    /// Moves a handle to a place in what the crop leaves of the photo, until `letGo` in one step.
    func drag(_ grip: MaskGrip, to place: CGPoint) {
        change(.place) { $0.dragMask(index: $1, grip: grip, x: place.x, y: place.y) }
    }

    func turn(by degrees: Double) { step { $0.turnMask(index: $1, degrees: degrees) } }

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

    private func step(_ act: (PhotoEditor, UInt32) -> Void) {
        guard let index else { return }
        desk.recolour { act($0, UInt32(index)) }
        desk.letGo()
    }

    private func change(_ change: Change, _ act: (PhotoEditor, UInt32) -> Void) {
        guard let index, !desk.isSaving else { return }
        changing = change
        desk.recolour { act($0, UInt32(index)) }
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
            let found = await desk.area(of: wish.index)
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

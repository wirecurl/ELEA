import EleaEngine
import Foundation
import Observation
import UIKit

/// A photo that somebody wants to edit.
@Observable
final class PhotoEditing {
    enum State {
        case opening
        case ready(EditDesk)
        /// It shows as the server draws it.
        case locked(EditLock)
        case failed(Problem)
        /// There is no graphics chip to draw with.
        case undrawn
    }

    private(set) var state = State.opening

    @ObservationIgnored let photo: Photo
    @ObservationIgnored let session: Session
    /// Pixels along each side of the picture of a look.
    @ObservationIgnored private let side: UInt32

    /// How long the server has for what it is making before it is asked again, and how often it is.
    @ObservationIgnored private let pause: Duration
    private static let patience = 20

    init(_ photo: Photo, session: Session, side: UInt32, pause: Duration = .seconds(1)) {
        self.photo = photo
        self.session = session
        self.side = side
        self.pause = pause
    }

    func open() async {
        if case .ready = state { return }
        state = .opening
        do throws(Problem) {
            for _ in 0..<Self.patience {
                switch try await session.openEditor(of: photo.key) {
                case .making:
                    guard (try? await Task.sleep(for: pause)) != nil else { return }
                case .locked(let lock): return state = .locked(lock)
                case .ready(let editor):
                    guard let developer = try? Developer.shared else { return state = .undrawn }
                    return state = .ready(EditDesk(editor, session: session, developer: developer, side: side))
                }
            }
            state = .locked(.lightAway)
        } catch {
            state = .failed(error)
        }
    }

    func close() {
        if case .ready(let desk) = state { desk.close() }
    }
}

/// What a photo is edited with.
@Observable
final class EditDesk {
    let preview: EditPreview
    let looks: Looks
    /// What the server does not draw, and so cannot be set.
    private let undrawn: Set<Amount>
    private(set) var state: EditState
    private(set) var crop: CropState
    /// Whether the photo is being cropped, straightened or tilted.
    private(set) var isReshaping = false
    private var amounts: [Amount: Double] = [:]
    private(set) var curves: ToneCurves
    /// What there is to set back.
    private(set) var changedSections: Set<EditSection> = []
    private(set) var masks: MaskList
    /// How often anything changed, for what is asked of the editor anew each time.
    private(set) var changes = 0
    /// What the server draws.
    let parts: [EditPart]
    /// Whether that is also a mask of several shapes.
    let drawsShapes: Bool
    /// Whether it draws masks that are left in a colour.
    let drawsTints: Bool
    /// Nothing changes meanwhile, as it would not be saved with the rest.
    private(set) var isSaving = false {
        didSet {
            looks.isHeld = isSaving
            goOn()
        }
    }
    /// Whether a finger is anywhere on the editor.
    @ObservationIgnored var isTouched = false {
        // What the finger held hears of its end in the same turn.
        didSet { if !isTouched { Task { goOn() } } }
    }
    /// What the edit is to start from once nobody holds anything of it.
    @ObservationIgnored private var found: Found?
    /// What else waits for that.
    @ObservationIgnored private var waiting: (() -> Void)?

    private enum Found {
        case light(Light)
        /// It is of no use.
        case picture
    }
    /// Why the edit was not saved.
    private(set) var problem: Problem?

    @ObservationIgnored let session: Session
    @ObservationIgnored private let editor: PhotoEditor
    /// Pixels along each side of a tile.
    @ObservationIgnored private let side: UInt32

    init(_ editor: PhotoEditor, session: Session, developer: Developer, side: UInt32) {
        self.editor = editor
        self.session = session
        self.side = side
        (state, crop, curves, masks) = (editor.state(), editor.crop(), ToneCurves(of: editor), editor.masks())
        let drawsMasks = editor.drawsMasks()
        (drawsShapes, drawsTints) = (editor.drawsShapes(), editor.drawsTints())
        parts = EditPart.allCases.filter { $0 != .masks || drawsMasks }
        undrawn = Set(EditPart.allAmounts.filter { !editor.draws(amount: $0) })
        preview = EditPreview(of: editor, by: developer)
        looks = Looks(for: editor, session: session, side: side)
        looks.onChange = { [weak self] in self?.changed() }
        readState()
    }

    /// How long to wait before the server is asked again that could not be, or that is making something.
    private static let pauses = [2, 10, 30].map(Duration.seconds)
    private static let making = Duration.seconds(1)
    private static let patience = 20

    /// Gets the light on the sensor behind the photo, which the edit starts from then. Until it is there, or where it cannot
    /// be had, the photo is edited without. Pauses are so many times as `long`.
    func followLight(long: Double = 1) async {
        let editor = editor
        var (pauses, patience) = (Self.pauses[...], Self.patience)
        while let said = try? await blocking({ editor.searchLight() }) {
            var pause: Duration?
            switch said {
            case .found(let light): found = .light(light)
            case .refused: found = .picture
            case .done: break
            case .making where patience > 0: (pause, patience) = (Self.making, patience - 1)
            case .making: break
            case .unknown: pause = pauses.popFirst()
            }
            goOn()
            guard let pause, (try? await Task.sleep(for: pause * long)) != nil else { return }
        }
    }

    /// Does something as soon as nobody holds anything of the edit, in place of what waits for that.
    func onceFree(_ act: @escaping () -> Void) {
        waiting = act
        goOn()
    }

    private func goOn() {
        guard !isTouched, !isReshaping, !isSaving else { return }
        takeLight()
        guard let waiting else { return }
        self.waiting = nil
        waiting()
    }

    private func takeLight() {
        guard let found else { return }
        self.found = nil
        // Nobody did anything about that.
        let problem = problem
        step {
            switch found {
            case .light(let light): $0.startFrom(light: light)
            case .picture: $0.leaveLight()
            }
        }
        self.problem = problem
    }

    func grip(of amount: Amount) -> DialGrip {
        DialGrip(
            dial: amount.dial(at: value(of: amount), hue: hue(of: amount)),
            value: { self.value(of: amount) },
            onChange: { value in
                if EditPart.crop.amounts.contains(amount) {
                    self.reshape { $0.setAmount(amount: amount, value: value) }
                } else {
                    self.recolour { $0.setAmount(amount: amount, value: value) }
                }
            },
            onLetGo: letGo,
            remember: remember
        )
    }

    /// How strong the look is.
    var strength: DialGrip {
        DialGrip(
            dial: Dial(name: .lookStrength, value: looks.laid?.strength ?? 0, range: 0...100, neutral: 100),
            value: { self.looks.laid?.strength ?? 0 },
            onChange: looks.setStrength,
            onLetGo: looks.letGo,
            remember: remember
        )
    }

    func draws(_ amount: Amount) -> Bool { !undrawn.contains(amount) }

    /// The numbers of a part that can be set.
    func amounts(of part: EditPart) -> [Amount] { part.amounts.filter(draws) }

    private func value(of amount: Amount) -> Double { amounts[amount] ?? 0 }

    /// That of the colour which a number is about.
    private func hue(of amount: Amount) -> Double {
        if case .tone(let tone, _) = amount { value(of: .tone(tone: tone, part: .hue)) } else { 0 }
    }

    func remember() -> () -> Void {
        let moment = editor.moment()
        return { self.step { $0.returnTo(moment: moment) } }
    }

    /// Whether the photo is large enough to be cut to a ratio.
    func takes(_ ratio: Ratio) -> Bool { editor.takesRatio(ratio: ratio) }

    /// Straightens and tilts the photo by its lines, or says why that changes nothing.
    func level() {
        var came = Levelling.changed
        // As quick as a few pictures of the screen.
        cut { came = $0.level() }
        switch came {
        case .changed: break
        case .level: session.notices.tell(String(localized: .editAutomaticLevel))
        case .unclear: session.notices.tell(String(localized: .editAutomaticUnclear))
        }
    }

    /// Changes how the photo is cut or lies in one step.
    func cut(_ act: (PhotoEditor) -> Void) {
        reshape(act)
        letGo()
    }

    /// Changes what of the photo shows and how it lies, until `letGo` in one step.
    func reshape(_ act: (PhotoEditor) -> Void) {
        guard !isSaving else { return }
        act(editor)
        isReshaping = true
        problem = nil
        // The picture is the same meanwhile: only where it lies is another.
        readState()
    }

    /// Changes light or colour, until `letGo` in one step.
    func recolour(_ act: (PhotoEditor) -> Void) {
        guard !isSaving else { return }
        act(editor)
        changed()
    }

    /// Whether there is room for a point more on a tone curve.
    func canSplit(_ channel: Channel) -> Bool { editor.canSplitCurve(channel: channel) }

    /// Makes grey what is at a place, 0 to 1 across and down the photo.
    func pickWhite(at place: CGPoint) -> Picking {
        var came = Picking.beside
        recolour { came = $0.pickWhite(x: place.x, y: place.y) }
        letGo()
        return came
    }

    /// Leaves a mask only where the photo has the colour of a place.
    func pickTint(of mask: Int, at place: CGPoint) -> Picking {
        var came = Picking.beside
        recolour { came = $0.pickMaskTint(index: UInt32(mask), x: place.x, y: place.y) }
        letGo()
        return came
    }

    /// Takes hold of the colour ranges that change what is at a place.
    func aim(_ part: ColourPart, at place: CGPoint) -> [ColourRange] { editor.aim(part: part, x: place.x, y: place.y) }

    /// A shape of a mask in what the crop leaves of the photo; nil for what is only painted or found.
    func outline(at place: MaskPlace) -> MaskOutline? {
        // Only that says when it is another one.
        _ = changes
        return editor.maskOutline(place: place)
    }

    /// The mask at a place with what a stroke is to begin there.
    func begun(at place: MaskPlace, joining: MaskJoining?) -> MaskState? {
        _ = changes
        return editor.begunMask(place: place, joining: joining)
    }

    /// Whether a further stroke fits.
    func takesStroke(at place: MaskPlace) -> Bool {
        _ = changes
        return editor.takesStroke(place: place)
    }

    /// How far a brush reaches around a place in what the crop leaves of the photo, where that is so wide.
    func reach(of brush: MaskBrush, at place: CGPoint, width: CGFloat) -> CGFloat {
        editor.brushRadius(brush: brush, x: place.x, y: place.y, width: width)
    }

    func beginStroke(
        at place: MaskPlace,
        joining: MaskJoining?,
        with brush: MaskBrush,
        from start: CGPoint,
        width: CGFloat
    ) -> Painting {
        editor.beginStroke(place: place, joining: joining, brush: brush, x: start.x, y: start.y, width: width)
    }

    /// Whether masks can be made of something the server finds.
    func offer(_ sought: Sought) -> Offer {
        _ = changes
        return editor.offer(sought: sought)
    }

    /// Whether it is found already for a further mask, or for a further shape of one.
    func knows(_ sought: Sought, for mask: Int?) -> Bool { editor.knows(sought: sought, index: mask.map(UInt32.init)) }

    /// What is in the way of that beside how many there are.
    func limit(for sought: Sought, in mask: Int?) -> MaskLimit? {
        _ = changes
        return editor.limitFor(sought: sought, index: mask.map(UInt32.init))
    }

    /// Has the server look for it, which may take minutes.
    func find(_ sought: Sought, _ search: SubjectSearch) async -> Finding {
        let editor = editor
        return (try? await blocking { editor.find(sought: sought, search: search) }) ?? .stopped
    }

    /// Who was found to be chosen for a mask of its own, or for a further shape of one.
    func persons(for mask: Int?) -> [PersonState] { editor.persons(index: mask.map(UInt32.init)) }

    /// Names who is at a place.
    func person(at place: CGPoint) -> String? { editor.personAt(x: place.x, y: place.y) }

    /// Where somebody is in what the crop leaves of the photo.
    func area(ofPerson map: String) async -> CGImage? {
        let editor = editor
        return (try? await blocking { editor.personArea(map: map).flatMap(CGImage.covering) }) ?? nil
    }

    /// What somebody looks like, to be shown in this size on any screen.
    func picture(ofPerson map: String, size: CGSize) async -> UIImage? {
        let editor = editor
        return
            (try? await blocking {
                editor.personPicture(map: map, aspect: size.width / size.height, height: UInt32(size.height * 3)).flatMap(
                    LoadedPicture.init
                )
            })?.image
    }

    /// Where a mask is.
    func area(of mask: Int) async -> MaskArea? {
        let editor = editor
        return (try? await blocking { editor.maskArea(index: UInt32(mask)) }) ?? nil
    }

    /// Where its mask is with what is being painted.
    func area(with painting: Painting) async -> MaskArea? {
        let editor = editor
        return (try? await blocking { editor.paintedArea(painting: painting) }) ?? nil
    }

    /// What an admin has yet to turn on before more can be made of a part of the photo.
    var improvementLack: ImprovementLack? { editor.improvementLack() }

    func improvable(_ improved: Improved) -> Improvable { editor.improvable(improved: improved) }

    /// What suits something that was found; empty where next to nothing of it is there.
    func starts(of map: String) async -> [ImprovementStart] {
        let editor = editor
        return (try? await blocking { editor.improvementStarts(map: map) }) ?? []
    }

    /// What the photo would be with so much of one, or without any.
    func improving(_ map: String, _ improvement: Improvement?, _ strength: UInt8) -> Improving? {
        editor.improving(map: map, improvement: improvement, strength: strength)
    }

    func picture(of stage: ImprovedStage) async -> UIImage? {
        let (editor, side) = (editor, side)
        return (try? await blocking { LoadedPicture(try editor.improvedTile(stage: stage, side: side)) })??.image
    }

    func reset(_ section: EditSection) { step { $0.resetSection(section: section) } }

    /// The end of a drag.
    func letGo() {
        editor.letGo()
        if isReshaping { preview.changed() }
        isReshaping = false
        readState()
        // What they were fitted to is another now, which takes too long to follow a finger.
        looks.followEdit()
        goOn()
    }

    private func readState() {
        changes += 1
        (state, crop, curves, masks) = (editor.state(), editor.crop(), ToneCurves(of: editor), editor.masks())
        changedSections = Set(EditPart.allCases.flatMap(\.sections).filter { editor.hasSection(section: $0) })
        for amount in EditPart.allAmounts { amounts[amount] = editor.amount(amount: amount) }
    }

    func undo() { step { $0.undo() } }
    func redo() { step { $0.redo() } }
    /// Shows the photo as its file is. Like any other step it can be undone, and counts once it is saved.
    func reset() { step { $0.reset() } }

    private func step(_ act: (PhotoEditor) -> Void) {
        guard !isSaving else { return }
        act(editor)
        changed()
        looks.followEdit()
    }

    private func changed() {
        problem = nil
        readState()
        // What is compared is what was there before.
        if !state.hasColour { preview.isPlain = false }
        preview.changed()
    }

    /// Not before the look that was chosen last is on the photo.
    var canSave: Bool { state.isWorthSaving && looks.awaited == nil }

    /// Returns whether it is saved.
    func save() async -> Bool {
        guard !isSaving else { return false }
        isSaving = true
        defer { isSaving = false }
        do throws(Problem) {
            try await session.save(editor)
            return true
        } catch {
            problem = error
            return false
        }
    }

    var hasMoreThanExposure: Bool { editor.hasMoreThanExposure() }

    func createPreset(_ name: String, in group: String?, isWhole: Bool) async throws(Problem) {
        let editor = editor
        try await blocking { try editor.createPreset(name: name, group: group, isWhole: isWhole) }
        session.notices.tell(String(localized: .presetSaved(name)))
    }

    func close() {
        preview.close()
        looks.close()
    }
}

/// The tone curve of each channel.
struct ToneCurves: Equatable {
    private let all: Curve
    private let red: Curve
    private let green: Curve
    private let blue: Curve

    init(of editor: PhotoEditor) {
        all = editor.curve(channel: .all)
        red = editor.curve(channel: .red)
        green = editor.curve(channel: .green)
        blue = editor.curve(channel: .blue)
    }

    subscript(channel: Channel) -> Curve {
        switch channel {
        case .all: all
        case .red: red
        case .green: green
        case .blue: blue
        }
    }
}

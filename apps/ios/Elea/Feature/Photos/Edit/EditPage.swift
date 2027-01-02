import EleaEngine
import SwiftUI

/// The photo in its edit, and the controls of one part of it: below it, or beside it where the page is wide or low. In full
/// screen they leave the photo as much room as they can, and a phone turns as that lies.
struct EditPage: View {
    let desk: EditDesk
    let onClose: () -> Void
    @State private var table: CropTable
    @State private var asks = false
    @State private var isKeeping = false
    @State private var part = EditPart.looks
    @State private var chosen: [EditPart: EditChoice] = [:]
    @State private var sections: SectionTables
    @State private var masking: Masking
    @State private var search: MaskSearch
    @State private var improvements: Improvements
    @State private var saving: EditSaving
    @State private var zoom: StageZoom
    @State private var isFull = false
    /// How the screen is turned for that, which waits while the photo is cropped.
    @State private var isAcross = false
    @State private var isTurning = false
    /// Whether somebody knows by now that a finger on the photo changes what is chosen.
    @AppStorage("photoSwiped") private var hasSwiped = false
    @ScaledMetric(relativeTo: .subheadline) private var textScale: CGFloat = 1
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var scenePhase

    private static let low: CGFloat = 480
    private static let panel: CGFloat = 392

    init(desk: EditDesk, onClose: @escaping () -> Void) {
        (self.desk, self.onClose) = (desk, onClose)
        _table = State(initialValue: CropTable(desk))
        _sections = State(initialValue: SectionTables(desk))
        let masking = Masking(desk)
        _masking = State(initialValue: masking)
        let search = MaskSearch(desk, for: masking)
        _search = State(initialValue: search)
        _improvements = State(initialValue: Improvements(desk))
        _saving = State(initialValue: EditSaving(desk, once: search))
        _zoom = State(initialValue: StageZoom(desk))
        _isAcross = State(initialValue: desk.crop.crop.width > desk.crop.crop.height)
    }

    var body: some View {
        GeometryReader { page in
            let size = page.size
            if size.width > size.height * 1.2 || size.height < Self.low {
                HStack(spacing: 0) {
                    if isFull { parts(isRail: true).frame(width: FullScreenSide.rail).modifier(fading) }
                    stage.ignoresSafeArea(.container, edges: isFull ? .vertical : [])
                    VStack(spacing: 0) {
                        bar(isNarrow: isFull)
                        controls(isFull ? .narrow : .beside)
                            .frame(maxHeight: .infinity)
                            // The column grows no further with the text, which would break within words.
                            .dynamicTypeSize(...(isFull ? .xxxLarge : .accessibility5))
                        if !isFull { parts(isRail: false).padding(.bottom, 4) }
                    }
                    .modifier(GlidingWidth(side(of: page)))
                    .animation(motion, value: isWide)
                    .modifier(fading)
                }
            } else {
                VStack(spacing: 0) {
                    bar(isNarrow: false).modifier(fading)
                    stage
                    Group {
                        controls(isFull ? .low : .below)
                        parts(isRail: false).padding(.bottom, page.safeAreaInsets.floatingOffset)
                    }
                    .modifier(fading)
                }
            }
        }
        .statusBarHidden(isFull)
        .persistentSystemOverlays(isFull ? .hidden : .automatic)
        .screenTurned(across: isFull ? isAcross : nil) { isFull = false }
        .background(Palette.page)
        .allowsHitTesting(!desk.isSaving)
        .sheet(isPresented: $isKeeping) { PresetSheet(desk: desk) }
        .alert(Text(.editDiscardTitle), isPresented: $asks) {
            Button(role: .destructive, action: onClose) { Text(.editDiscard) }
            Button(role: .cancel) {
            } label: {
                Text(.cancel)
            }
        } message: {
            Text(.editDiscardText)
        }
        .task {
            desk.session.refreshPresets()
            await desk.preview.widen()
            // Its tiles are drawn from more colours, too.
            improvements.follow()
        }
        .onAppear(perform: improvements.appear)
        .task { await desk.followLight() }
        .gesture(TouchWatch { desk.isTouched = $0 })
        .task(id: desk.session.presetChanges) { await desk.looks.read() }
        .onChange(of: zoom.scale) { desk.preview.enlargement = zoom.scale }
        .onChange(of: part) {
            sections.tools.stop()
            masking.pickTint(false)
            search.dropPersons()
            followPhoto()
        }
        .onChange(of: lies, followPhoto)
        .onChange(of: desk.changes) {
            search.follow()
            search.hush()
            improvements.follow()
        }
        .onChange(of: masking.index, search.follow)
        .onChange(of: scenePhase) {
            switch scenePhase {
            case .active:
                search.appear()
                improvements.appear()
            case .background:
                search.disappear()
                improvements.disappear()
            default: break
            }
        }
        .onDisappear {
            saving.giveUp()
            search.drop()
            improvements.disappear()
        }
        .onChange(of: chosen) { sections.tools.stop() }
        .accessibilityAction(.escape) { if search.choice != nil { search.drop() } else if isFull { isFull = false } else { close() } }
    }

    private func bar(isNarrow: Bool) -> some View {
        EditBar(desk: desk, search: search, saving: saving, isNarrow: isNarrow, isFull: $isFull, onClose: close) {
            saving.save(then: onClose)
        }
    }

    /// Whether the photo is wider than high.
    private var lies: Bool { desk.crop.crop.width > desk.crop.crop.height }

    private func followPhoto() {
        if part != .crop || !isFull { isAcross = lies }
    }

    /// Whether the controls are more than a list of numbers.
    private var isWide: Bool {
        switch part {
        case .looks, .crop: true
        case .masks: false
        case .light, .colour, .detail: if case .section = chosen[part] { true } else { false }
        }
    }

    private func side(of page: GeometryProxy) -> CGFloat {
        guard isFull else { return min(Self.panel, page.size.width / 2) }
        let crop = desk.crop.crop
        let height = page.size.height + page.safeAreaInsets.top + page.safeAreaInsets.bottom
        return FullScreenSide.width(
            beside: crop.width / crop.height,
            in: CGSize(width: page.size.width, height: height),
            isWide: isWide,
            textScale: textScale
        )
    }

    /// Lets the controls go while a finger turns something on the photo, which is what one looks at then.
    private var fading: some ViewModifier { Fading(isGone: isFull && isTurning) }

    @ViewBuilder
    private func controls(_ place: ControlPlace) -> some View {
        switch part {
        case .looks:
            LookPage(desk: desk, improvements: improvements, isGrid: place.isBeside) {
                isKeeping = true
            } onAdjust: { mask in
                masking.choose(mask)
                withAnimation(motion) { part = .masks }
            }
        case .crop: CropControls(desk: desk, table: table, isList: place.isBeside)
        case .light, .colour, .detail: AmountControls(desk: desk, part: part, tables: sections, place: place, chosen: $chosen[part])
        case .masks: MaskControls(desk: desk, masking: masking, search: search, place: place)
        }
    }

    /// What a swipe over the photo turns.
    private var turned: DialGrip? {
        switch part {
        case .looks:
            if improvements.part == .photo {
                desk.looks.laid?.isMixable == true ? desk.strength : nil
            } else {
                improvements.laid == nil ? nil : improvements.strength
            }
        case .crop: nil
        case .masks: search.choice == nil ? masking.grip : nil
        case .light, .colour, .detail: if case .amount(let amount) = chosen[part] ?? part.first { desk.grip(of: amount) } else { nil }
        }
    }

    private func parts(isRail: Bool) -> some View {
        TabPill(places: desk.parts, selected: part, isRail: isRail) { next in
            withAnimation(motion) { part = next }
        }
    }

    private var motion: Animation? { reduceMotion ? nil : .smooth(duration: 0.3) }

    private var stage: some View {
        CropStage(desk: desk, table: table, zoom: zoom, isCropping: part == .crop)
            .overlay { masks }
            .overlay { touched }
            .overlay {
                if part == .masks, search.choice == nil, let place = zoom.shown { MaskForReaders(masking: masking, place: place) }
            }
            .padding(.horizontal, isFull ? 0 : 8)
            .padding(.vertical, isFull ? 0 : 4)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .overlay {
                if isFull, isTurning, let grip = sections.tools.grip ?? turned {
                    TurnSign(dial: grip.dial, subject: sections.tools.grip == nil ? nil : sections.tools.told).transition(.opacity)
                }
            }
            .overlay(alignment: .bottom) { notes.padding(.horizontal, 8).padding(.bottom, 12) }
    }

    /// Where they are, or who can be chosen for one.
    @ViewBuilder private var masks: some View {
        if part == .masks, let place = zoom.shown {
            if let choice = search.choice {
                PersonStage(choice: choice, place: place).opacity(desk.preview.isPlain ? 0 : 1)
            } else {
                MaskStage(masking: masking, place: place)
            }
        }
    }

    /// Takes the fingers, which do something else while the photo is cropped.
    @ViewBuilder private var touched: some View {
        if part == .crop {
            TouchSurface { CropRecognizer(table) }.accessibilityHidden(true)
        } else {
            let touches = EditTouches(
                desk: desk,
                tools: sections.tools,
                masking: part == .masks ? masking : nil,
                search: part == .masks ? search : nil,
                grip: turned,
                zoom: zoom,
                onTurn: follow,
                motion: motion
            )
            TouchSurface {
                StageRecognizer(touches)
            } update: {
                $0.touches = touches
            }
            .accessibilityElement()
            .accessibilityLabel(Text(.editPhoto))
            .accessibilityValue(Text(verbatim: zoom.scale.formatted(.percent.precision(.fractionLength(0)))))
            .accessibilityAddTraits(.isImage)
            .accessibilityActions { zooming }
        }
    }

    private func follow(_ turning: Turning) {
        withAnimation(.easeOut(duration: 0.15)) { isTurning = turning == .begun }
        if turning == .done(isChanged: true) { hasSwiped = true }
    }

    /// What two fingers do, for who cannot use them here.
    @ViewBuilder private var zooming: some View {
        // The full screen has no room for its icon.
        if desk.state.hasColour { Button(action: { desk.preview.isPlain.toggle() }, label: { Text(.editCompareSpoken) }) }
        Button(action: { zoom.grow(isLarger: true) }, label: { Text(.makeLarger) })
        if zoom.isEnlarged {
            Button(action: { zoom.grow(isLarger: false) }, label: { Text(.makeSmaller) })
            Button(action: { zoom.step(across: -1, down: 0) }, label: { Text(.moveLeft) })
            Button(action: { zoom.step(across: 1, down: 0) }, label: { Text(.moveRight) })
            Button(action: { zoom.step(across: 0, down: -1) }, label: { Text(.moveUp) })
            Button(action: { zoom.step(across: 0, down: 1) }, label: { Text(.moveDown) })
        }
    }

    private var notes: some View {
        VStack(spacing: 8) {
            NoticePill(notices: desk.session.notices)
            if isFull, !hasSwiped, turned != nil, sections.tools.tool == nil, !isTurning {
                // VoiceOver moves the slider.
                FloatingNote(text: Text(.editSwipeHint)).accessibilityHidden(true).allowsHitTesting(false)
            }
            if let told = sections.tools.told ?? masking.told, !(isFull && isTurning) {
                // It asks for a tap on the photo, some of which it covers.
                FloatingNote(text: Text(verbatim: told))
                    .allowsHitTesting(false)
                    .onChange(of: told, initial: true) { AccessibilityNotification.Announcement(told).post() }
            }
            if !(isFull && isTurning) { SearchNote(search: search) }
            if desk.preview.problem != nil { FloatingNote(text: Text(.editNotDrawn)) { desk.preview.changed() } }
            if let problem = desk.problem { FloatingNote(text: Text(verbatim: problem.message)) }
        }
    }

    private func close() {
        if desk.isSaving { return }
        // Nobody has saved what they may be about to discard.
        saving.giveUp()
        if desk.state.isChanged || search.isAwaited { asks = true } else { onClose() }
    }
}

/// The way back, what can be done with the edit as a whole, and saving it.
struct EditBar: View {
    static let margin: CGFloat = 8

    let desk: EditDesk
    let search: MaskSearch
    let saving: EditSaving
    /// In two rows.
    let isNarrow: Bool
    @Binding var isFull: Bool
    let onClose: () -> Void
    let onSave: () -> Void

    var body: some View {
        Group {
            if isNarrow {
                VStack(spacing: 0) {
                    HStack(spacing: 0) {
                        close
                        Spacer(minLength: 0)
                        steps
                        screen
                    }
                    HStack(spacing: 0) {
                        more
                        Spacer(minLength: 0)
                        save
                    }
                }
                .padding(.horizontal, 4)
            } else {
                // Holding the photo compares as well.
                ViewThatFits(in: .horizontal) {
                    line(compares: !isFull)
                    line(compares: false)
                }
                .padding(.horizontal, Self.margin)
            }
        }
        .padding(.vertical, 4)
        // As the system's own bars: they keep their size and show what is held in large.
        .dynamicTypeSize(...DynamicTypeSize.xLarge)
    }

    private func line(compares: Bool) -> some View {
        HStack(spacing: 0) {
            close
            Spacer(minLength: 0)
            steps
            if compares { CompareAction(preview: desk.preview).disabled(!desk.state.hasColour) }
            screen
            more
            Spacer(minLength: 0)
            save
        }
    }

    private var close: some View { IconAction(icon: .lucideX, name: .editClose, action: onClose) }

    @ViewBuilder private var steps: some View {
        // What is looked for or to be chosen was the last thing somebody did.
        IconAction(icon: .lucideUndo2, name: .undo) { if !search.drop() { desk.undo() } }
            .disabled(!desk.state.canUndo && !search.isOpen)
        IconAction(icon: .lucideRedo2, name: .editRedo, action: desk.redo).disabled(!desk.state.canRedo)
    }

    private var screen: some View {
        IconAction(icon: isFull ? .lucideMinimize : .lucideMaximize, name: isFull ? .editFullLeave : .editFull) { isFull.toggle() }
    }

    private var more: some View {
        IconMenu(icon: .lucideEllipsisVertical, name: .moreActions) {
            MenuAction(icon: .lucideRotateCcw, name: .editReset, action: desk.reset).disabled(desk.state.isPlain)
        }
    }

    private var save: some View {
        SaveButton(isBusy: desk.isSaving || saving.isWaiting, action: onSave).disabled(!saving.isPossible)
    }
}

private struct Fading: ViewModifier {
    let isGone: Bool

    func body(content: Content) -> some View { content.opacity(isGone ? 0 : 1) }
}

private struct SaveButton: View {
    let isBusy: Bool
    let action: () -> Void
    @Environment(\.isEnabled) private var isEnabled

    var body: some View {
        Button(action: action) {
            ZStack {
                Text(.save).type(.labelLarge).opacity(isBusy ? 0 : 1)
                if isBusy { ProgressView().tint(Palette.onAccent) }
            }
            .foregroundStyle(isEnabled ? Palette.onAccent : Palette.secondaryText)
        }
        .buttonStyle(.borderedProminent)
        .buttonBorderShape(.capsule)
        .tint(Palette.accent)
        .allowsHitTesting(!isBusy)
        .accessibilityLabel(Text(.save))
    }
}

/// Shows the photo without light and colour for as long as it is held. VoiceOver, which holds nothing, switches it.
private struct CompareAction: View {
    let preview: EditPreview
    @Environment(\.isEnabled) private var isEnabled

    var body: some View {
        Lucide(.lucideColumns2)
            .foregroundStyle(Palette.text)
            .opacity(isEnabled ? (preview.isPlain ? 0.5 : 1) : 0.3)
            .frame(width: 46, height: 46)
            .contentShape(.rect)
            .onLongPressGesture(minimumDuration: .infinity, maximumDistance: 60, perform: {}) { preview.isPlain = $0 && isEnabled }
            .accessibilityElement()
            .accessibilityLabel(Text(.editCompareSpoken))
            .accessibilityValue(Text(preview.isPlain ? .editShowsPlain : .editShowsEdit))
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { preview.isPlain.toggle() }
            .accessibilityShowsLargeContentViewer {
                Image(.lucideColumns2)
                Text(.editCompareColour)
            }
    }
}

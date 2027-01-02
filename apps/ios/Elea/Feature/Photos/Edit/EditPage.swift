import EleaEngine
import SwiftUI

/// The photo in its edit, and the controls of one part of it: below it, or beside it where the page is wide or low.
struct EditPage: View {
    let desk: EditDesk
    let onClose: () -> Void
    @State private var table: CropTable
    @State private var asks = false
    @State private var isKeeping = false
    @State private var part = EditPart.looks
    @State private var chosen: [EditPart: EditChoice] = [:]
    @State private var sections: SectionTables
    @State private var zoom: StageZoom
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private static let low: CGFloat = 480
    private static let panel: CGFloat = 360

    init(desk: EditDesk, onClose: @escaping () -> Void) {
        (self.desk, self.onClose) = (desk, onClose)
        _table = State(initialValue: CropTable(desk))
        _sections = State(initialValue: SectionTables(desk))
        _zoom = State(initialValue: StageZoom(desk))
    }

    var body: some View {
        GeometryReader { page in
            let size = page.size
            if size.width > size.height * 1.2 || size.height < Self.low {
                HStack(spacing: 0) {
                    stage
                    VStack(spacing: 0) {
                        bar
                        controls(isBeside: true).frame(maxHeight: .infinity)
                        parts.padding(.bottom, 4)
                    }
                    .frame(width: min(Self.panel, size.width / 2))
                }
            } else {
                VStack(spacing: 0) {
                    bar
                    stage
                    controls(isBeside: false)
                    parts.padding(.bottom, page.safeAreaInsets.floatingOffset)
                }
            }
        }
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
        }
        .task(id: desk.session.presetChanges) { await desk.looks.read() }
        .onChange(of: zoom.scale) { desk.preview.enlargement = zoom.scale }
        .onChange(of: part) { sections.tools.stop() }
        .onChange(of: chosen) { sections.tools.stop() }
        .accessibilityAction(.escape, close)
    }

    private var bar: some View {
        EditBar(desk: desk, onClose: close) {
            Task { if await desk.save() { onClose() } }
        }
    }

    @ViewBuilder
    private func controls(isBeside: Bool) -> some View {
        switch part {
        case .looks: LookControls(desk: desk, isGrid: isBeside) { isKeeping = true }
        case .crop: CropControls(desk: desk, table: table, isList: isBeside)
        case .light, .colour, .detail: AmountControls(desk: desk, part: part, tables: sections, isList: isBeside, chosen: $chosen[part])
        }
    }

    /// What a swipe over the photo turns.
    private var turned: DialGrip? {
        switch part {
        case .looks: desk.looks.laid?.isMixable == true ? desk.strength : nil
        case .crop: nil
        case .light, .colour, .detail: if case .amount(let amount) = chosen[part] ?? part.first { desk.grip(of: amount) } else { nil }
        }
    }

    private var parts: some View {
        TabPill(places: EditPart.allCases, selected: part) { next in
            withAnimation(motion) { part = next }
        }
    }

    private var motion: Animation? { reduceMotion ? nil : .smooth(duration: 0.3) }

    private var stage: some View {
        CropStage(desk: desk, table: table, zoom: zoom, isCropping: part == .crop)
            .overlay { touched }
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .overlay(alignment: .bottom) { notes.padding(.bottom, 12) }
    }

    /// Takes the fingers, which do something else while the photo is cropped.
    @ViewBuilder private var touched: some View {
        if part == .crop {
            TouchSurface { CropRecognizer(table) }.accessibilityHidden(true)
        } else {
            let touches = EditTouches(desk: desk, tools: sections.tools, grip: turned, zoom: zoom, motion: motion)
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

    /// What two fingers do, for who cannot use them here.
    @ViewBuilder private var zooming: some View {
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
            if let told = sections.tools.told {
                FloatingNote(text: Text(verbatim: told))
                    .onChange(of: told, initial: true) { AccessibilityNotification.Announcement(told).post() }
            }
            if desk.preview.problem != nil { FloatingNote(text: Text(.editNotDrawn)) { desk.preview.changed() } }
            if let problem = desk.problem { FloatingNote(text: Text(verbatim: problem.message)) }
        }
    }

    private func close() {
        if desk.isSaving { return }
        if desk.state.isChanged { asks = true } else { onClose() }
    }
}

/// The way back, what can be done with the edit as a whole, and saving it.
struct EditBar: View {
    static let margin: CGFloat = 8

    let desk: EditDesk
    let onClose: () -> Void
    let onSave: () -> Void

    var body: some View {
        HStack(spacing: 0) {
            IconAction(icon: .lucideX, name: .editClose, action: onClose)
            Spacer(minLength: 0)
            IconAction(icon: .lucideUndo2, name: .undo, action: desk.undo).disabled(!desk.state.canUndo)
            IconAction(icon: .lucideRedo2, name: .editRedo, action: desk.redo).disabled(!desk.state.canRedo)
            CompareAction(preview: desk.preview).disabled(!desk.state.hasColour)
            IconMenu(icon: .lucideEllipsisVertical, name: .moreActions) {
                MenuAction(icon: .lucideRotateCcw, name: .editReset, action: desk.reset).disabled(desk.state.isPlain)
            }
            Spacer(minLength: 0)
            SaveButton(isBusy: desk.isSaving, action: onSave).disabled(!desk.canSave)
        }
        .padding(.horizontal, Self.margin)
        .padding(.vertical, 4)
        // As the system's own bars: they keep their size and show what is held in large.
        .dynamicTypeSize(...DynamicTypeSize.xLarge)
    }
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

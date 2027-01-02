import EleaEngine
import SwiftUI

/// The photo in its edit, and the controls of one part of it: below it, or beside it where the page is wide or low.
struct EditPage: View {
    let desk: EditDesk
    let onClose: () -> Void
    @State private var asks = false
    @State private var isKeeping = false
    @State private var part = EditPart.looks
    @State private var chosen: [EditPart: Amount] = [:]
    @State private var stageWidth: CGFloat = 0

    private static let low: CGFloat = 480
    private static let panel: CGFloat = 360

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
        case .light, .colour: AmountControls(desk: desk, amounts: part.amounts, isList: isBeside, chosen: $chosen[part])
        }
    }

    /// What a swipe over the photo turns.
    private var turned: DialGrip? {
        if part == .looks { return desk.looks.laid?.isMixable == true ? desk.strength : nil }
        return (chosen[part] ?? part.amounts.first).map(desk.grip)
    }

    private var parts: some View { TabPill(places: EditPart.allCases, selected: part) { part = $0 } }

    private var stage: some View {
        EditStage(preview: desk.preview)
            .contentShape(.rect)
            .onGeometryChange(for: CGFloat.self) {
                $0.size.width
            } action: {
                stageWidth = $0
            }
            .gesture(StageGesture(touches: EditTouches(desk: desk, grip: turned, width: stageWidth)))
            .accessibilityElement()
            .accessibilityLabel(Text(.editPhoto))
            .accessibilityAddTraits(.isImage)
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .overlay(alignment: .bottom) { notes.padding(.bottom, 12) }
    }

    private var notes: some View {
        VStack(spacing: 8) {
            NoticePill(notices: desk.session.notices)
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
            SaveButton(isBusy: desk.isSaving, action: onSave).disabled(!desk.state.isWorthSaving)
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

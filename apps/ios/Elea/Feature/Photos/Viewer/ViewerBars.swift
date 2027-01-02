import EleaEngine
import SwiftUI

/// The way back, when the photo was taken, and what went wrong.
struct ViewerTopBar: View {
    let model: ViewerModel
    let onClose: () -> Void

    var body: some View {
        if let framer = model.framer {
            if framer.isCovered(by: ViewerFramingBar.room) { ViewerFramingBar(model: model, framer: framer) }
        } else {
            bar
        }
    }

    private var bar: some View {
        VStack(spacing: 8) {
            HStack(spacing: 4) {
                IconAction(icon: .lucideX, name: .close, action: onClose)
                PhotoTitle(photo: model.photo)
                if model.photo.isLive {
                    IconAction(icon: .lucideCircleDotDashed, name: .livePlay, action: model.playMotion)
                }
                if model.showsNames, model.canFrame {
                    IconAction(icon: .lucideUserPlus, name: .faceAdd) { model.frame(nil) }
                }
                if model.canShowNames {
                    let isOn = model.showsNames || model.pointed != nil
                    IconAction(icon: .lucideScanFace, name: .viewerNames, isOn: isOn, action: model.toggleNames)
                }
            }
            .floatingActions()
            if model.failsToPlay {
                FloatingNote(text: Text(model.photo.isVideo ? .videoFailed : .liveFailed)) {
                    model.photo.isVideo ? model.begin() : model.playMotion()
                }
            }
            if model.isPreview { FloatingNote(text: Text(.previewOnly)) }
            if let problem = model.problem { FloatingNote(text: Text(verbatim: problem.message)) }
        }
    }
}

/// What to do with the frame around somebody, at the foot of the screen, or at the top where it would be in the way.
private struct ViewerFramingBar: View {
    /// More than it takes with what is between it and the edge.
    static let room: CGFloat = 170

    let model: ViewerModel
    let framer: Framer

    var body: some View {
        FramingBar(
            isPlaced: framer.frame != nil,
            isMove: framer.face != nil,
            isDone: framer.isDone,
            onCancel: model.endFraming,
            onSubmit: model.submitFrame
        )
    }
}

extension Photo {
    /// When it was taken. A `Text` with a format would show that in the time zone of the device, whatever the format says.
    var day: Text { Text(verbatim: Date(clock: taken).formatted(.clock.day().month(.wide).year())) }
    var time: Text { Text(verbatim: Date(clock: taken).formatted(.clock.weekday(.wide).hour().minute())) }
}

private struct PhotoTitle: View {
    let photo: Photo

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            photo.day.type(.labelLarge)
            photo.time.type(.bodySmall)
        }
        // Greys are lost on the glass over some photos.
        .foregroundStyle(Palette.text)
        .lineLimit(1)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.trailing, 12)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

/// What can be done with the photo, and over it how far a video is.
struct ViewerBottomBar: View {
    let model: ViewerModel

    @State private var isInforming = false
    @State private var isAsking = false
    @State private var isAdding = false
    @State private var isEditing = false
    @State private var isResetting = false

    var body: some View {
        @Bindable var model = model
        VStack(spacing: 8) {
            NoticePill(notices: model.session.notices)
            if let framer = model.framer {
                if !framer.isCovered(by: ViewerFramingBar.room) { ViewerFramingBar(model: model, framer: framer) }
            } else {
                bar
            }
        }
        .frame(maxWidth: .infinity)
        .sheet(isPresented: $isInforming) { InfoSheet(model: model) }
        .sheet(isPresented: $isAdding) { AddToAlbumSheet(keys: [model.photo.key], session: model.session) }
        .fullScreenCover(isPresented: $isEditing) { EditScreen(photo: model.photo, session: model.session) }
        .resetQuestion(isPresented: $isResetting, photo: model.photo, session: model.session)
        .task(id: [model.photo.key, Int64(model.photo.version)]) { await model.readEdit() }
        .personSheet($model.shownPerson, session: model.session)
        .peopleQuestions(model.dealings, onPlaced: model.endFraming)
        .trashQuestion(isPresented: $isAsking, isShared: model.photo.isShared) { Task { await model.trash() } }
    }

    private var bar: some View {
        VStack(spacing: 8) {
            FoundTexts(texts: model.photos.texts(of: model.photo.key))
            if model.photo.isVideo, let playback = model.playback, playback.phase == .ready {
                PlaybackBar(playback: playback, onMute: model.mute)
            }
            HStack(spacing: 4) {
                let isFavorite = model.photo.isFavorite
                if !model.photo.isAlbumOnly {
                    IconAction(
                        icon: isFavorite ? .lucideHeartFilled : .lucideHeart,
                        name: isFavorite ? .favoriteRemove : .favoriteAdd
                    ) {
                        Task { await model.toggleFavorite() }
                    }
                    .sensoryFeedback(.selection, trigger: isFavorite)
                }
                if model.canEdit { IconAction(icon: .lucideSlidersHorizontal, name: .edit) { isEditing = true } }
                IconAction(icon: .lucideInfo, name: .info) { isInforming = true }
                if !model.photo.isAlbumOnly {
                    IconAction(icon: .lucideTrash2, name: .trashMove) { isAsking = true }
                }
                if hasMore { IconMenu(icon: .lucideEllipsisVertical, name: .moreActions) { more } }
            }
            .floatingActions()
        }
    }

    private var hasMore: Bool { !model.photo.isAlbumOnly || model.album?.role == .owner || canRemove }
    private var canRemove: Bool { model.photo.isRemovable && model.album?.isSmart == false }

    @ViewBuilder
    private var more: some View {
        if !model.photo.isAlbumOnly {
            MenuAction(icon: .lucideSquarePlus, name: .albumAddTitle) { isAdding = true }
        }
        if model.canEdit, model.isEdited {
            MenuAction(icon: .lucideRotateCcw, name: .editReset) { isResetting = true }
        }
        if let person = model.person {
            // One that is looked at alone is meant alone, not with its stack.
            CorrectionActions(person: person, photos: 1, dealings: model.dealings) { [key = model.photo.key] () throws(Problem) in
                try await model.session.faces(of: person.id, in: key)
            }
        }
        if model.album?.role == .owner {
            MenuAction(
                icon: model.isCover ? .lucideImages : .lucideWallpaper,
                name: model.isCover ? .albumCoverAutomatic : .albumCoverChoose
            ) {
                Task { await model.toggleCover() }
            }
        }
        if canRemove {
            MenuAction(icon: .lucideImageMinus, name: .albumRemove) { Task { await model.removeFromAlbum() } }
        }
    }
}

private struct PlaybackBar: View {
    let playback: Playback
    let onMute: (Bool) -> Void

    var body: some View {
        HStack(spacing: 8) {
            if playback.isPlaying {
                IconAction(icon: .lucidePause, name: .videoPause, action: playback.pause)
            } else {
                IconAction(icon: .lucidePlay, name: .videoPlay, action: playback.play)
            }
            let length = max(playback.duration, 0.1)
            Slider(
                value: Binding {
                    min(playback.position, length)
                } set: {
                    playback.seek(to: $0)
                },
                in: 0...length
            ) {
                Text(.videoPosition)
            } onEditingChanged: {
                playback.scrub($0)
            }
            .tint(Palette.text)
            .accessibilityValue(Text(verbatim: time))
            Text(verbatim: time)
                .type(.bodySmall)
                .monospacedDigit()
                .lineLimit(1)
                .fixedSize()
                .foregroundStyle(Palette.text)
                .accessibilityHidden(true)
            if playback.isMuted {
                IconAction(icon: .lucideVolumeX, name: .videoUnmute) { onMute(false) }
            } else {
                IconAction(icon: .lucideVolume2, name: .videoMute) { onMute(true) }
            }
        }
        .floatingActions()
    }

    private var time: String { "\(playback.position.asLength) / \(playback.duration.asLength)" }
}

private extension Double {
    /// These seconds as `1:05`.
    var asLength: String { Duration.seconds(self).asLength }
}

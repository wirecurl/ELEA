import EleaEngine
import SwiftUI

/// The way back, when the photo was taken, and what went wrong.
struct ViewerTopBar: View {
    let model: ViewerModel
    let onClose: () -> Void

    var body: some View {
        VStack(spacing: 8) {
            HStack(spacing: 4) {
                IconAction(icon: .lucideX, name: .close, action: onClose)
                PhotoTitle(photo: model.photo)
                if model.photo.isLive {
                    IconAction(icon: .lucideCircleDotDashed, name: .livePlay, action: model.playMotion)
                }
            }
            .floatingActions()
            if model.failsToPlay {
                ViewerNote(text: Text(model.photo.isVideo ? .videoFailed : .liveFailed)) {
                    model.photo.isVideo ? model.begin() : model.playMotion()
                }
            }
            if model.isPreview { ViewerNote(text: Text(.previewOnly)) }
            if let problem = model.problem { ViewerNote(text: Text(verbatim: problem.message)) }
        }
    }
}

private struct PhotoTitle: View {
    let photo: Photo

    var body: some View {
        let taken = Date(clock: photo.taken)
        VStack(alignment: .leading, spacing: 0) {
            Text(taken, format: .clock.day().month(.wide).year()).type(.labelLarge)
            Text(taken, format: .clock.weekday(.wide).hour().minute()).type(.bodySmall)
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

private struct ViewerNote: View {
    let text: Text
    var onRetry: (() -> Void)?

    var body: some View {
        HStack(spacing: 12) {
            text.type(.bodyMedium).foregroundStyle(Palette.text)
            if let onRetry {
                Button(action: onRetry) { Text(.retry).type(.labelLarge).foregroundStyle(Palette.accent) }.buttonStyle(.plain)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .glassEffect(.regular, in: .rect(cornerRadius: 20))
    }
}

/// What can be done with the photo, and over it how far a video is.
struct ViewerBottomBar: View {
    let model: ViewerModel

    @State private var isInforming = false
    @State private var isAsking = false
    @State private var isAdding = false

    var body: some View {
        VStack(spacing: 8) {
            NoticePill(notices: model.session.notices)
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
                IconAction(icon: .lucideInfo, name: .info) { isInforming = true }
                if !model.photo.isAlbumOnly {
                    IconAction(icon: .lucideTrash2, name: .trashMove) { isAsking = true }
                }
                if hasMore { IconMenu(icon: .lucideEllipsisVertical, name: .moreActions) { more } }
            }
            .floatingActions()
        }
        .frame(maxWidth: .infinity)
        .sheet(isPresented: $isInforming) { InfoSheet(photo: model.photo, album: model.photos.album, session: model.session) }
        .sheet(isPresented: $isAdding) { AddToAlbumSheet(keys: [model.photo.key], session: model.session) }
        .trashQuestion(isPresented: $isAsking, isShared: model.photo.isShared) { Task { await model.trash() } }
    }

    private var hasMore: Bool { !model.photo.isAlbumOnly || model.album?.role == .owner || canRemove }
    private var canRemove: Bool { model.photo.isRemovable && model.album?.isSmart == false }

    @ViewBuilder
    private var more: some View {
        if !model.photo.isAlbumOnly {
            MenuAction(icon: .lucideSquarePlus, name: .albumAddTitle) { isAdding = true }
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

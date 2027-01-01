import EleaEngine
import SwiftUI

/// What lies on the photo of a page: who is who, or the frame that is put around somebody.
struct PhotoOverlay: View {
    let model: ViewerModel
    let photo: Photo
    let spot: PhotoSpot

    var body: some View {
        ZStack {
            if let framer = model.framer, framer.spot === spot {
                FaceStage(framer: framer)
            } else if model.showsFaces {
                FaceTags(model: model, photo: photo, spot: spot).transition(.opacity)
            }
        }
        .animation(.easeOut(duration: 0.2), value: model.showsFaces)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// A frame around each face, with a tag that opens what can be done about it.
private struct FaceTags: View {
    private static let gap: CGFloat = 6
    /// The smallest side of a frame that is itself what is tapped.
    private static let target: CGFloat = 44

    let model: ViewerModel
    let photo: Photo
    let spot: PhotoSpot

    @State private var faces: OpenFaces?
    @State private var sizes: [String: CGSize] = [:]

    /// A face and where its frame is on the page.
    private struct Seen: Identifiable {
        let face: PhotoFace
        let label: LocalizedStringResource
        let frame: CGRect
        var id: String { face.id }
    }

    var body: some View {
        let seen = seen
        let places = places(of: seen)
        ZStack {
            Canvas { context, _ in
                for face in seen { context.strokeFrame(face.frame, isDashed: !face.face.isNamed) }
            }
            .allowsHitTesting(false)
            .accessibilityHidden(true)
            // Where a tag goes depends on how large it is.
            ForEach(seen) { face in
                FaceTag(text: face.face.tag)
                    .fixedSize()
                    .onGeometryChange(for: CGSize.self, of: \.size) { sizes[face.id] = $0 }
                    .hidden()
            }
            if let places {
                ForEach(Array(zip(seen, places)), id: \.0.id) { face, place in
                    button(for: face, at: place)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .task(id: isCurrent) {
            if faces == nil { faces = try? model.session.people.faces(in: photo.key) }
            // Only the photo that is looked at is worth asking the server about.
            guard isCurrent else { return }
            await model.session.people.want()
            await faces?.ask()
        }
    }

    private var isCurrent: Bool { model.photo.key == photo.key }

    private var seen: [Seen] {
        let all = (faces?.all ?? []).filter { $0.face.frame != nil }
        return all.enumerated().compactMap { index, face in
            guard model.showsNames || face.id == model.pointed, let frame = face.face.frame else { return nil }
            let shown = frame.on(spot.photo).intersection(spot.photo)
            guard shown.intersects(spot.page) else { return nil }
            return Seen(face: face, label: face.rank < 2 ? face.tag : .faceTagUnnamed(index + 1, all.count), frame: shown)
        }
    }

    /// Nil until each tag was measured.
    private func places(of seen: [Seen]) -> [CGRect?]? {
        var tagged: [Tagged] = []
        for face in seen {
            guard let size = sizes[face.id] else { return nil }
            tagged.append(Tagged(frame: face.frame, tag: size, rank: face.face.rank))
        }
        let bounds = spot.photo.intersection(spot.free)
        return TagPlaces.find(for: tagged, in: bounds.isEmpty ? spot.free : bounds, gap: Self.gap)
    }

    private func button(for seen: Seen, at place: CGRect?) -> some View {
        Menu {
            FaceMenu(
                face: seen.face,
                isShared: photo.isShared,
                dealings: model.dealings,
                onShow: { model.shownPerson = $0 },
                onMove: model.canFrame ? { model.frame(seen.face) } : nil
            )
        } label: {
            if place != nil {
                // The touch reaches beyond what is this small, while a larger tag would keep those next to it away.
                FaceTag(text: seen.face.tag).padding(.vertical, 7).contentShape(.rect)
            } else {
                Color.clear
                    .frame(width: max(seen.frame.width, Self.target), height: max(seen.frame.height, Self.target))
                    .contentShape(.rect)
            }
        }
        .buttonStyle(.plain)
        .tint(Palette.text)
        .accessibilityLabel(Text(seen.label))
        .position(x: place?.midX ?? seen.frame.midX, y: place?.midY ?? seen.frame.midY)
        // A small face in front of a large one stays within reach.
        .zIndex(place == nil ? -seen.frame.width * seen.frame.height : 1)
    }
}

private struct FaceTag: View {
    let text: LocalizedStringResource
    @ScaledMetric(relativeTo: .subheadline) private var widest: CGFloat = 160

    var body: some View {
        Text(text)
            .type(.labelLarge)
            .foregroundStyle(Palette.text)
            .lineLimit(1)
            .frame(maxWidth: widest)
            .fixedSize()
            .padding(.horizontal, 12)
            .padding(.vertical, 5)
            .background(Palette.card.opacity(0.94), in: .capsule)
            .shadow(color: .black.opacity(0.25), radius: 2, y: 1)
    }
}

private extension PhotoFace {
    /// Whose tag comes first: those with a name, then those who may have one.
    var rank: Int { isNamed ? 0 : guess != nil ? 1 : 2 }

    var tag: LocalizedStringResource {
        if isNamed { "\(face.name)" } else if let guess { .peopleIsThis(guess.name) } else { .personAddName }
    }
}

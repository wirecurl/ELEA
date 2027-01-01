import EleaEngine
import SwiftUI

/// The face somebody is shown by.
struct FaceImage: View {
    let face: String?
    let session: Session
    /// Where it is, if that may change, and the picture with it.
    var frame: Frame?

    @State private var picture: LoadedPicture?

    var body: some View {
        Palette.inactive
            .aspectRatio(1, contentMode: .fit)
            .overlay {
                if let picture {
                    Image(uiImage: picture.image).resizable().scaledToFill()
                } else {
                    Lucide(.lucideUserRound, size: 20).foregroundStyle(Palette.secondaryText)
                }
            }
            .clipShape(.circle)
            .accessibilityHidden(true)
            .task(id: Cutout(face: face, frame: frame)) { if let face { picture = await session.face(face) } }
    }
}

private struct Cutout: Equatable {
    let face: String?
    let frame: Frame?
}

extension View {
    /// Marks a face that is chosen among others.
    @ViewBuilder
    func faceRing(_ isChosen: Bool) -> some View {
        padding(isChosen ? 6 : 0).overlay { if isChosen { Circle().strokeBorder(Palette.accent, lineWidth: 3) } }
    }
}

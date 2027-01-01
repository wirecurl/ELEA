import EleaEngine
import SwiftUI

/// What can be done with a person as a whole.
struct PersonActions: View {
    let person: Person
    let dealings: PeopleDealings

    private var session: Session { dealings.session }

    var body: some View {
        MenuAction(icon: .lucidePencil, name: person.name.isEmpty ? .personAddName : .personRename) { dealings.ask(.name(person)) }
        MenuAction(icon: .lucideMerge, name: .personMerge) { dealings.ask(.merge(person)) }
        if person.face != nil {
            MenuAction(icon: .lucideWallpaper, name: .personCover) { dealings.ask(.cover(person)) }
        }
        Divider()
        if !person.name.isEmpty {
            MenuAction(icon: .lucideUserX, name: .personRemoveName) {
                dealings.act { () throws(Problem) in try await session.rename(person, to: "") }
            }
        }
        MenuAction(
            icon: person.isHidden ? .lucideEye : .lucideEyeOff,
            name: person.isHidden ? .personShow : .personHide
        ) {
            dealings.act { () throws(Problem) in try await session.setHidden(person, !person.isHidden) }
        }
    }
}

/// What can be said about photos that show somebody else than the person whose page they are on.
struct CorrectionActions: View {
    let person: Person
    let photos: Int
    let dealings: PeopleDealings
    var onRemove: () -> Void = {}
    /// The faces it is about.
    let faces: () async throws(Problem) -> Faces

    var body: some View {
        MenuAction(icon: .lucideUserX, name: person.name.isEmpty ? .personNotThem : .personNotNamed(person.name)) {
            ask {
                dealings.remove($0, of: person, photos: photos)
                onRemove()
            }
        }
        MenuAction(icon: .lucideUserPen, name: .personSomebodyElse) { ask { dealings.ask(.instead(person, $0, photos: photos)) } }
    }

    private func ask(_ then: @escaping (Faces) -> Void) {
        Task { do throws(Problem) { then(try await faces()) } catch { dealings.problem = error } }
    }
}

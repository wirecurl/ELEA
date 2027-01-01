import EleaEngine
import SwiftUI

/// What can be done about a face in a photo.
struct FaceMenu: View {
    let face: PhotoFace
    let isShared: Bool
    let dealings: PeopleDealings
    /// Opens the photos of the person with this id.
    let onShow: (String) -> Void
    /// Shows where the face is.
    var onPoint: (() -> Void)?
    /// Lets the user move the frame, if somebody drew it.
    var onMove: (() -> Void)?

    var body: some View {
        if let guess = face.guess {
            MenuAction(icon: .lucideCheck, name: .faceYes(guess.name)) { dealings.confirm(guess) }
            MenuAction(icon: .lucideX, name: .personNotNamed(guess.name)) { dealings.deny(guess) }
        }
        if let person = face.face.person {
            MenuAction(icon: .lucideImages, name: face.isNamed ? .faceShowPerson(face.face.name) : .faceShowGroup) { onShow(person) }
        }
        if let onPoint { MenuAction(icon: .lucideScanFace, name: .facePoint, action: onPoint) }
        if face.isNamed || face.guess != nil {
            MenuAction(icon: .lucideUserPen, name: .personSomebodyElse) { dealings.ask(whoIs: face, isShared: isShared) }
        } else {
            MenuAction(icon: .lucidePencil, name: .personAddName) { dealings.ask(whoIs: face, isShared: isShared) }
        }
        if let person = face.face.person {
            MenuAction(icon: .lucideUserX, name: face.isNamed ? .personNotNamed(face.face.name) : .personNotThem) {
                dealings.reject(face, of: person)
            }
            MenuAction(icon: .lucideWallpaper, name: .personUseAsCover) {
                dealings.act { () throws(Problem) in try await dealings.session.setFace(of: person, to: face.id) }
            }
        }
        Divider()
        if face.isDrawn {
            if let onMove { MenuAction(icon: .lucideSquareDashed, name: .faceFrameMove, action: onMove) }
            MenuAction(icon: .lucideTrash2, name: .faceFrameRemove) { dealings.dismiss(face) }
        } else {
            MenuAction(icon: .lucideBan, name: .faceNotAFace) { dealings.dismiss(face) }
        }
    }
}

extension PeopleDealings {
    /// A group nobody named yet is named as a whole, a face in none or in the wrong one on its own.
    func ask(whoIs face: PhotoFace, isShared: Bool) {
        if !face.isNamed, let person = face.face.person.flatMap({ session.people.state[$0] }) {
            ask(.name(person))
        } else {
            ask(.whose(face, isShared: isShared))
        }
    }

    func confirm(_ guess: Guess) {
        act { () throws(Problem) in
            let done = String(localized: .faceAssigned(guess.name))
            try await self.session.assign(.these(ids: [guess.face]), to: .known(person: guess.person), done: done)
        }
    }

    func deny(_ guess: Guess) { act { () throws(Problem) in try await self.session.deny(guess) } }

    func reject(_ face: PhotoFace, of person: String) {
        act { () throws(Problem) in
            let done = String(localized: face.isNamed ? .faceNotNamed(face.face.name) : .faceRemoved)
            try await self.session.reject(.these(ids: [face.id]), of: person, done: done)
        }
    }

    func dismiss(_ face: PhotoFace) { act { () throws(Problem) in try await self.session.dismiss(face) } }
}

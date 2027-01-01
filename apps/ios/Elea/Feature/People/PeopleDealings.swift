import EleaEngine
import Foundation
import Observation

/// What is asked about people before something happens to them, and what came of it.
@Observable
final class PeopleDealings {
    enum Question: Equatable {
        /// Who they are: another name, or somebody there is already.
        case name(Person)
        case merge(Person)
        /// By which of their faces they are shown.
        case cover(Person)
        /// Who is in so many photos instead of the person.
        case instead(Person, Faces, photos: Int)
        /// Who a face is, of a photo of the shared library or the personal one.
        case whose(PhotoFace, isShared: Bool)
        case framed(NewFace)
    }

    var question: Question?
    /// Why the last one was not done.
    var problem: Problem?

    @ObservationIgnored let session: Session

    init(session: Session) { self.session = session }

    func ask(_ question: Question) {
        problem = nil
        self.question = question
    }

    /// Does what was decided, for which the question goes.
    func act(_ action: @escaping () async throws(Problem) -> Void) {
        question = nil
        Task { do throws(Problem) { try await action() } catch { problem = error } }
    }

    /// Says that so many photos do not show the person, in whose place somebody else may be.
    func remove(_ faces: Faces, of person: Person, photos: Int) {
        act { () throws(Problem) in
            try await self.session.reject(faces, of: person.id, done: String(localized: .personPhotosRemoved(photos)))
        }
    }
}

/// A frame a user put around somebody nobody found.
struct NewFace: Equatable {
    /// The photo.
    let key: Int64
    let frame: Frame
    /// The turn and crop of the photo it was put in.
    let geometry: String?
    let isShared: Bool
}

extension PeopleDealings.Question: Identifiable {
    var id: String {
        switch self {
        case .name(let person): "name \(person.id)"
        case .merge(let person): "merge \(person.id)"
        case .cover(let person): "cover \(person.id)"
        case .instead(let person, _, _): "instead \(person.id)"
        case .whose(let face, _): "whose \(face.id)"
        case .framed: "framed"
        }
    }
}

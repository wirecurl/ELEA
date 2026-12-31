import EleaEngine
import Observation

/// Signing out, from the question to the answer of the server.
@Observable
final class Leaving {
    var isAsking = false
    /// Changes that would be lost.
    private(set) var unsent = 0
    private(set) var isBusy = false
    private(set) var problem: Problem?

    /// Nobody should agree before it is known what goes.
    func ask(_ session: Session) async {
        problem = nil
        do throws(Problem) {
            unsent = try await session.unsentChanges()
            isAsking = true
        } catch {
            problem = error
        }
    }

    func leave(_ session: Session) async {
        if isBusy { return }
        isBusy = true
        problem = nil
        do throws(Problem) { try await session.signOut() } catch { problem = error }
        isBusy = false
    }
}

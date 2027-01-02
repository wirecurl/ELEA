import CoreMotion
import SwiftUI

/// Tells iOS which ways up the app shows.
final class AppDelegate: NSObject, UIApplicationDelegate {
    func application(_ application: UIApplication, supportedInterfaceOrientationsFor window: UIWindow?) -> UIInterfaceOrientationMask {
        ScreenTurn.allowed
    }
}

/// Turns the screen of a phone, also for a user who does not have it turn by itself. Larger ones show the app however they are
/// held. Nothing of it is kept, so an app that starts anew turns as ever.
enum ScreenTurn {
    private static let canTurn = UIDevice.current.userInterfaceIdiom == .phone
    private static let free: UIInterfaceOrientationMask = canTurn ? .allButUpsideDown : .all

    private(set) static var allowed = free
    /// How the app showed before it was turned.
    private static var before: UIInterfaceOrientation?

    /// Keeps the screen across, either way round, or upright until `release`.
    static func hold(isAcross: Bool) {
        guard canTurn else { return }
        if before == nil {
            before = scenes.first?.effectiveGeometry.interfaceOrientation ?? .portrait
            UIDevice.current.beginGeneratingDeviceOrientationNotifications()
        }
        show(isAcross ? .landscape : .portrait, allowing: isAcross ? .landscape : .portrait)
    }

    /// Lets the screen turn as the user wants it to, beginning with how the phone is held.
    static func release() {
        guard let before else { return }
        show(way(of: UIDevice.current.orientation, before: before), allowing: free)
        UIDevice.current.endGeneratingDeviceOrientationNotifications()
        Self.before = nil
    }

    /// How to show what is held like this. A phone that lies flat, or whose screen is not to turn, does not tell.
    static func way(of device: UIDeviceOrientation, before: UIInterfaceOrientation) -> UIInterfaceOrientationMask {
        if device.isLandscape { return .landscape }
        return device == .portrait || before.isPortrait ? .portrait : .landscape
    }

    private static var scenes: [UIWindowScene] { UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene } }

    private static func show(_ way: UIInterfaceOrientationMask, allowing allowed: UIInterfaceOrientationMask) {
        self.allowed = allowed
        for scene in scenes {
            for window in scene.windows {
                var top = window.rootViewController
                while let next = top?.presentedViewController { top = next }
                top?.setNeedsUpdateOfSupportedInterfaceOrientations()
            }
            // Where it is refused the app shows as it did, which is no loss.
            scene.requestGeometryUpdate(.iOS(interfaceOrientations: way)) { _ in }
        }
    }

    /// Returns once somebody who held the phone across holds it upright again.
    fileprivate static func turnedBack() async -> Bool {
        let motion = CMMotionManager()
        guard canTurn, motion.isDeviceMotionAvailable else { return false }
        motion.startDeviceMotionUpdates()
        defer { motion.stopDeviceMotionUpdates() }
        var phone = HeldPhone()
        while (try? await Task.sleep(for: .milliseconds(200))) != nil {
            if let down = motion.deviceMotion?.gravity, phone.isBack(x: down.x, y: down.y) { return true }
        }
        return false
    }
}

/// How a phone is held, by where down is for it: to the right and up its screen, 1 at most.
nonisolated struct HeldPhone {
    private var wasAcross = false

    /// Whether it is upright now and was held across before. Lying flat it is neither.
    mutating func isBack(x: Double, y: Double) -> Bool {
        guard hypot(x, y) > 0.5 else { return false }
        let degrees = abs(atan2(x, -y)) * 180 / .pi
        if (60...120).contains(degrees) { wasAcross = true }
        return wasAcross && degrees <= 25
    }
}

extension View {
    /// Has the screen stay across or upright while that is not nil and the view shows. A phone that is turned back from across
    /// calls `onTurnedBack`.
    func screenTurned(across isAcross: Bool?, onTurnedBack: @escaping () -> Void) -> some View {
        onChange(of: isAcross, initial: true) { if let isAcross { ScreenTurn.hold(isAcross: isAcross) } else { ScreenTurn.release() } }
            .onDisappear(perform: ScreenTurn.release)
            .task(id: isAcross) { if isAcross == true, await ScreenTurn.turnedBack() { onTurnedBack() } }
    }
}

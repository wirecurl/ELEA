import EleaEngine
import Foundation
import Network
import Synchronization
import UIKit

/// How things stand for sending photos.
nonisolated struct Conditions: Equatable, Sendable {
    enum Connection: Sendable {
        case none
        case free
        /// Mobile data, or the hotspot of another phone.
        case costly
        /// The person asked this network or the phone to save data.
        case saving
    }

    var connection = Connection.none
    var isCharging = false
    /// From 0 to 1.
    var battery: Float = 1
    var isLowPower = false
    var isHot = false
    /// Somebody looks at the app.
    var isOpen = true
}

/// Why nothing is sent, although something is left.
nonisolated enum Hold: Equatable, Sendable {
    case access
    case connection
    case wifi
    case charger
    case lowPower
    case heat
    case storage
    /// It is away or in trouble and asked again later.
    case server(Problem)
    /// Files that could not be read or sent are tried again later.
    case rest
}

nonisolated enum Plan: Equatable, Sendable {
    case go(Wish)
    case hold(Hold)

    /// Below this the phone keeps what it has for the person.
    static let leastBattery: Float = 0.2

    init(_ now: Conditions, _ settings: BackupSettings) {
        let isFree = now.connection == .free
        let photos = isFree || now.connection == .costly && settings.photosOverMobile
        let videos = isFree || now.connection == .costly && settings.videosOverMobile
        self =
            if now.connection == .none {
                .hold(.connection)
            } else if now.isHot {
                .hold(.heat)
            } else if now.isLowPower, !now.isCharging {
                .hold(.lowPower)
            } else if !now.isCharging, settings.onlyWhileCharging || now.battery < Self.leastBattery {
                .hold(.charger)
            } else if !photos, !videos {
                .hold(.wifi)
            } else {
                // Fetching from iCloud and sending again costs twice, and a whole library takes hours.
                .go(Wish(photos: photos, videos: videos, inCloud: now.isCharging && isFree, backlog: now.isCharging || now.isOpen))
            }
    }
}

/// Knows the conditions and tells when they change.
nonisolated protocol PhoneConditions: Sendable {
    func now() async -> Conditions
    var changes: AsyncStream<Void> { get }
}

nonisolated final class SystemConditions: PhoneConditions {
    private struct Known {
        var connection: Conditions.Connection?
        var waiting: [CheckedContinuation<Conditions.Connection, Never>] = []
    }

    let changes: AsyncStream<Void>
    private let changed: AsyncStream<Void>.Continuation
    private let monitor = NWPathMonitor()
    private let known = Mutex(Known())

    init() {
        (changes, changed) = AsyncStream.makeStream(bufferingPolicy: .bufferingNewest(1))
        monitor.pathUpdateHandler = { [weak self] in self?.take(Conditions.Connection($0)) }
        monitor.start(queue: .global(qos: .utility))
        let names = [
            UIDevice.batteryStateDidChangeNotification, .NSProcessInfoPowerStateDidChange,
            ProcessInfo.thermalStateDidChangeNotification,
        ]
        // Never removed: this lives as long as the app.
        for name in names {
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: nil) { [changed] _ in changed.yield() }
        }
    }

    func now() async -> Conditions {
        let connection = await connection()
        return await MainActor.run {
            let device = UIDevice.current
            device.isBatteryMonitoringEnabled = true
            let process = ProcessInfo.processInfo
            return Conditions(
                connection: connection,
                isCharging: device.batteryState == .charging || device.batteryState == .full,
                // The simulator has none and says -1.
                battery: device.batteryLevel < 0 ? 1 : device.batteryLevel,
                isLowPower: process.isLowPowerModeEnabled,
                isHot: process.thermalState == .serious || process.thermalState == .critical,
                isOpen: UIApplication.shared.applicationState != .background
            )
        }
    }

    /// Right after the start of the app nobody knows it yet.
    private func connection() async -> Conditions.Connection {
        await withCheckedContinuation { continuation in
            let connection = known.withLock { known in
                if known.connection == nil { known.waiting.append(continuation) }
                return known.connection
            }
            if let connection { continuation.resume(returning: connection) }
        }
    }

    private func take(_ connection: Conditions.Connection) {
        let (isNew, waiting) = known.withLock { known in
            defer { known = Known(connection: connection) }
            return (known.connection != connection, known.waiting)
        }
        for waiter in waiting { waiter.resume(returning: connection) }
        if isNew { changed.yield() }
    }
}

extension Conditions.Connection {
    fileprivate nonisolated init(_ path: NWPath) {
        self =
            if path.status != .satisfied {
                .none
            } else if path.isConstrained {
                .saving
            } else if path.isExpensive {
                .costly
            } else {
                .free
            }
    }
}

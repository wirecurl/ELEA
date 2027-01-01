import EleaEngine
import Foundation

extension Backup {
    /// How the backup is doing, in a few words.
    var headline: LocalizedStringResource {
        guard let status else { return .backupOff }
        if let hold { return hold.title }
        if isSending { return .backupRunning }
        if status.photosLeft + status.videosLeft > 0 { return isBusy ? .backupRunning : .backupHoldRest }
        if isBusy { return .backupSearching }
        if status.failed > 0 { return .backupDoneExcept }
        if status.photosBackedUp + status.videosBackedUp == 0 { return .backupEmpty }
        return access == .some ? .backupDoneSome : .backupDone
    }

    /// Whether the person has to do something, or nothing goes on.
    var needsAttention: Bool {
        switch hold {
        case .access, .storage: true
        case nil: (status?.failed ?? 0) > (status?.deleted ?? 0)
        default: false
        }
    }
}

extension Hold {
    var title: LocalizedStringResource {
        switch self {
        case .access: .backupAccessTitle
        case .connection: .backupHoldConnection
        case .wifi: .backupHoldWifi
        case .charger: .backupHoldCharger
        case .lowPower: .backupHoldLowPower
        case .heat: .backupHoldHeat
        case .storage: .backupHoldStorage
        case .server: .backupHoldServer
        case .rest: .backupHoldRest
        }
    }

    /// What the title does not say yet.
    var text: String? {
        switch self {
        case .access, .connection, .wifi, .lowPower, .rest: nil
        case .charger: String(localized: .backupHoldChargerText)
        case .heat: String(localized: .backupHoldHeatText)
        case .storage: String(localized: .backupHoldStorageText)
        case .server(let problem): problem.message
        }
    }

    /// Whether trying at once may help.
    var canTry: Bool {
        switch self {
        case .server, .rest: true
        default: false
        }
    }
}

extension BackupProposal {
    /// What goes where, and that what is added later goes there as well.
    func text(tellsOfNew: Bool) -> String {
        let facts = String(
            localized: .backupConfirmFacts(counted(photos: photos, videos: videos), serverName(account.server), account.username)
        )
        return tellsOfNew ? facts + "\n\n" + String(localized: .backupConfirmNew) : facts
    }
}

/// So many photos and so many videos, without those there are none of.
func counted(photos: UInt32, videos: UInt32) -> String {
    let photo = String(localized: .backupPhotoCount(Int(photos)))
    let video = String(localized: .backupVideoCount(Int(videos)))
    if videos == 0 { return photo }
    return photos == 0 ? video : String(localized: .backupBoth(photo, video))
}

/// A time in milliseconds since 1970, with its day unless that is today.
func moment(_ milliseconds: Int64) -> String {
    let date = Date(timeIntervalSince1970: Double(milliseconds) / 1000)
    if Calendar.current.isDateInToday(date) { return date.formatted(date: .omitted, time: .shortened) }
    return date.formatted(date: .abbreviated, time: .shortened)
}

extension FailedFile {
    var why: String {
        switch reason {
        case "payload_too_large", "http_413": String(localized: .backupFailedTooLarge)
        case "unsupported_media": String(localized: .backupFailedUnsupported)
        case "deleted": String(localized: .backupFailedDeleted)
        default: String(localized: .backupFailedOther(reason))
        }
    }
}

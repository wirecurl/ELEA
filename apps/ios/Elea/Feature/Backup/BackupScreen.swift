import EleaEngine
import SwiftUI

/// How the backup of this device is doing and what it may do, or the way to turn it on.
struct BackupScreen: View {
    let backup: Backup
    let onLeftOut: () -> Void

    var body: some View {
        CardPage(title: Text(.backup)) {
            if let settings = backup.settings, let status = backup.status {
                StatusCard(backup: backup, status: status)
                if backup.access == .some, backup.hold != .access {
                    AccessCard(title: .backupSomeTitle, text: .backupSomeText)
                }
                if status.failed > 0 {
                    Segments {
                        LinkRow(icon: .lucideTriangleAlert, title: Text(.backupFailedCount(Int(status.failed))), action: onLeftOut)
                    }
                }
                Terms(backup: backup, settings: settings)
            } else {
                Introduction(backup: backup)
            }
        }
    }
}

private struct Introduction: View {
    let backup: Backup
    @State private var isBusy = false
    @State private var proposal: BackupProposal?
    @State private var problem: Problem?

    var body: some View {
        VStack(spacing: 24) {
            VStack(spacing: 16) {
                Lucide(.lucideCloudUpload, size: 44).foregroundStyle(Palette.accent)
                Text(.backupIntro).type(.bodyLarge).foregroundStyle(Palette.text).multilineTextAlignment(.center)
            }
            .padding(.horizontal, 12)
            if backup.access == .denied {
                AccessCard(title: .backupAccessTitle, text: .backupAccessText)
            } else {
                ActionButton(title: .backupStart, isBusy: isBusy) { run(propose) }
                if let problem {
                    Text(verbatim: problem.message).type(.bodyMedium).foregroundStyle(Palette.error).multilineTextAlignment(.center)
                }
            }
        }
        .frame(maxWidth: 420)
        .frame(maxWidth: .infinity)
        .padding(.top, 32)
        .alert(Text(.backupConfirmTitle), isPresented: isAsking, presenting: proposal) { proposal in
            Button {
                run { await backup.turnOn(proposal) }
            } label: {
                Text(.backupStart)
            }
            Button(role: .cancel) {
            } label: {
                Text(.cancel)
            }
        } message: {
            Text(verbatim: $0.text(tellsOfNew: backup.access == .all))
        }
    }

    private var isAsking: Binding<Bool> {
        Binding {
            proposal != nil
        } set: {
            if !$0 { proposal = nil }
        }
    }

    private func run(_ work: @escaping () async -> Void) {
        Task {
            isBusy = true
            await work()
            isBusy = false
        }
    }

    private func propose() async {
        do throws(Problem) {
            problem = nil
            proposal = try await backup.propose()
        } catch {
            problem = error
        }
    }
}

/// What the app may see is changed in the settings of the system, from where the person comes back.
private struct AccessCard: View {
    let title: LocalizedStringResource
    let text: LocalizedStringResource
    @Environment(\.openURL) private var openURL

    var body: some View {
        InfoCard(icon: .lucideImages, title: title, isUrgent: true) {
            Text(text).type(.bodyMedium).foregroundStyle(Palette.secondaryText)
            if let settings = URL(string: UIApplication.openSettingsURLString) {
                QuietButton(title: .openSettings) { openURL(settings) }.padding(.leading, -16)
            }
        }
    }
}

private struct StatusCard: View {
    let backup: Backup
    let status: BackupStatus

    var body: some View {
        if backup.hold == .access {
            AccessCard(title: .backupAccessTitle, text: .backupAccessText)
        } else {
            InfoCard(icon: icon, title: backup.headline, isUrgent: backup.needsAttention) {
                if let text = backup.hold?.text { Text(verbatim: text).type(.bodyMedium).foregroundStyle(Palette.text) }
                if backup.hold?.canTry == true, let next = status.awayUntil ?? status.nextTry {
                    Text(.backupNextTry(moment(next))).type(.bodyMedium).foregroundStyle(Palette.text)
                }
                if isLeft {
                    Text(.backupLeft(counted(photos: status.photosLeft, videos: status.videosLeft)))
                        .type(.bodyLarge)
                        .foregroundStyle(Palette.text)
                }
                if backup.isSending { quiet(Text(.backupLeavable)) }
                if status.photosBackedUp + status.videosBackedUp > 0 {
                    quiet(Text(.backupBackedUp(counted(photos: status.photosBackedUp, videos: status.videosBackedUp))))
                }
                if let last = status.succeeded { quiet(Text(.backupLast(moment(last)))) }
                if backup.hold?.canTry == true {
                    QuietButton(title: .backupTryNow) { Task { await backup.tryNow() } }.padding(.leading, -16)
                }
            }
        }
    }

    private var isLeft: Bool { status.photosLeft + status.videosLeft > 0 }

    private var icon: ImageResource {
        if backup.needsAttention { return .lucideTriangleAlert }
        if backup.hold != nil { return .lucideClock }
        return isLeft || backup.isBusy ? .lucideCloudUpload : .lucideCircleCheck
    }

    private func quiet(_ text: Text) -> some View { text.type(.bodyMedium).foregroundStyle(Palette.secondaryText) }
}

private struct InfoCard<Content: View>: View {
    let icon: ImageResource
    let title: LocalizedStringResource
    let isUrgent: Bool
    @ViewBuilder let content: Content

    var body: some View {
        Segments {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 12) {
                    Lucide(icon, size: 24).foregroundStyle(isUrgent ? Palette.error : Palette.accent)
                    Text(title).type(.titleLarge).foregroundStyle(Palette.text).accessibilityAddTraits(.isHeader)
                }
                content
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(20)
        }
    }
}

private struct Terms: View {
    let backup: Backup
    let settings: BackupSettings

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            CardSection(title: Text(.backupWhatAndWhen)) {
                row(.lucideSmartphone, .backupSwitch, \.isOn)
                row(.lucideScan, .backupScreenshots, \.screenshots)
                row(.lucideCamera, .backupMobilePhotos, \.photosOverMobile)
                row(.lucideVideo, .backupMobileVideos, \.videosOverMobile)
                row(.lucideBatteryCharging, .backupOnlyCharging, \.onlyWhileCharging)
            }
            Text(.backupHint)
                .type(.bodySmall)
                .foregroundStyle(Palette.secondaryText)
                .padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin)
        }
    }

    private func row(
        _ icon: ImageResource,
        _ title: LocalizedStringResource,
        _ setting: WritableKeyPath<BackupSettings, Bool>
    ) -> some View {
        SwitchRow(icon: icon, title: Text(title), isOn: settings[keyPath: setting]) { isOn in
            Task { await backup.change { $0[keyPath: setting] = isOn } }
        }
    }
}

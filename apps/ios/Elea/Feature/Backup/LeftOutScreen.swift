import EleaEngine
import SwiftUI

/// The files the server refused, and those the person deleted there, each with the way to send it all the same.
struct LeftOutScreen: View {
    let backup: Backup
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var files: [FailedFile]?

    var body: some View {
        CardPage(title: Text(.backupFailed)) {
            if let files {
                if files.isEmpty {
                    EmptyState(icon: .lucideCircleCheck, title: .backupFailedNone, text: .backupFailedNoneText)
                        .frame(maxWidth: .infinity)
                        .padding(.top, 48)
                } else {
                    Text(.backupFailedText)
                        .type(.bodyMedium)
                        .foregroundStyle(Palette.secondaryText)
                        .padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin)
                    LazyVStack(spacing: Metrics.segmentGap) {
                        ForEach(files, id: \.self) { file in
                            row(file)
                                .background(Palette.card)
                                .clipShape(SegmentShape(isFirst: file == files.first, isLast: file == files.last))
                        }
                    }
                    if files.count > 1 {
                        QuietButton(title: .backupRetryAll) { retry(nil) }.frame(maxWidth: .infinity)
                    }
                }
            }
        }
        .task(id: backup.status?.failed) { files = await backup.failures() }
    }

    private func row(_ file: FailedFile) -> some View {
        let isLarge = typeSize.isAccessibilitySize
        let layout = isLarge ? AnyLayout(VStackLayout(alignment: .leading, spacing: 0)) : AnyLayout(HStackLayout(spacing: 8))
        return layout {
            RowText(
                icon: file.role.isVideo ? .lucideVideo : .lucideCamera,
                title: Text(verbatim: file.name),
                detail: Text(verbatim: file.why)
            )
            QuietButton(title: .backupRetry) { retry(file.localId) }
                .padding(isLarge ? .leading : .trailing, -16)
                .accessibilityLabel(Text(.backupRetryFile(file.name)))
        }
        .cardRow()
    }

    private func retry(_ localId: String?) {
        Task {
            await backup.retry(localId)
            files = await backup.failures()
        }
    }
}

extension FileRole {
    fileprivate var isVideo: Bool {
        switch self {
        case .video, .pairedVideo, .fullSizeVideo, .fullSizePairedVideo: true
        case .photo, .alternatePhoto, .fullSizePhoto: false
        }
    }
}

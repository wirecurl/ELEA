import EleaEngine
import SwiftUI

struct PhotosScreen: View {
    let session: Session
    let returns: Int

    private var library: LibraryState { session.library }

    var body: some View {
        TitlePage(title: .photos, returns: returns) {
            VStack(spacing: 24) {
                VStack(alignment: .leading, spacing: 8) {
                    if let count = library.photoCount {
                        Text(.photoCount(count)).type(.bodyMedium).foregroundStyle(Palette.secondaryText)
                    }
                    if library.isRefreshing {
                        HStack(spacing: 10) {
                            ProgressView().tint(Palette.secondaryText)
                            Text(.refreshing).type(.bodyMedium).foregroundStyle(Palette.secondaryText)
                        }
                    } else if let problem = library.problem {
                        ProblemText(problem.message)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin)
                Unbuilt(icon: .lucideImages)
            }
        }
        .refreshable { session.refresh() }
    }
}

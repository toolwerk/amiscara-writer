import SwiftUI

/// Right side of a series window until the editor comes (#86): the chosen
/// chapter with book folder and file.
struct ChapterPlaceholder: View {
    let session: SeriesSession

    var body: some View {
        Group {
            if let ref = session.selection, let chapter = session.chapter(ref) {
                VStack(spacing: 8) {
                    Text(chapter.label)
                        .font(.title2)
                    Text(verbatim: "\(ref.bookFolder) / \(ref.file)")
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                    Text("Der Editor folgt")
                        .foregroundStyle(.tertiary)
                        .padding(.top, 12)
                }
            } else {
                Text("Kapitel in der Gliederung wählen")
                    .foregroundStyle(.secondary)
            }
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

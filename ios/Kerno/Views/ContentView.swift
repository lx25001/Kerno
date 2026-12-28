import SwiftUI

struct ContentView: View {
    @EnvironmentObject private var store: WorkspaceStore
    @EnvironmentObject private var syncEngine: SyncEngine
    @Environment(\.colorScheme) private var colorScheme

    @Binding var themePrefRaw: String
    @Binding var fontStyleRaw: String
    @Binding var fontSize: Double

    @State private var showSettings = false
    @State private var columnVisibility: NavigationSplitViewVisibility = .automatic

    private var palette: KernoPalette {
        KernoPalette.forScheme(colorScheme)
    }

    var body: some View {
        ZStack(alignment: .bottom) {
            NavigationSplitView(columnVisibility: $columnVisibility) {
                SidebarView(onOpenSettings: { showSettings = true })
            } detail: {
                if let doc = store.selectedDocument {
                    EditorView(
                        doc: doc,
                        fontStyle: KernoFontStyle(rawValue: fontStyleRaw) ?? .sans,
                        fontSize: CGFloat(fontSize)
                    )
                } else {
                    VStack(spacing: 14) {
                        Image(systemName: "doc.text")
                            .font(.system(size: 36, weight: .light))
                            .foregroundStyle(palette.muted)
                        Text("选择或新建一篇 Markdown 笔记")
                            .font(.subheadline)
                            .foregroundStyle(palette.muted)
                        Button("新建笔记") {
                            _ = store.createDocument()
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(palette.accent)
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(palette.background)
                }
            }
            .tint(palette.accent)

            if let toast = store.toastMessage {
                Text(toast)
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .background(Color.black.opacity(0.78))
                    .clipShape(Capsule())
                    .padding(.bottom, 46)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .animation(.easeInOut(duration: 0.2), value: store.toastMessage)
        .sheet(isPresented: $showSettings) {
            SettingsView(
                themePrefRaw: $themePrefRaw,
                fontStyleRaw: $fontStyleRaw,
                fontSize: $fontSize
            )
        }
    }
}

import SwiftUI

@main
struct KernoApp: App {
    @StateObject private var syncEngine: SyncEngine
    @StateObject private var store: WorkspaceStore
    @AppStorage("kerno.theme") private var themePrefRaw: String = KernoThemePreference.system.rawValue
    @AppStorage("kerno.fontStyle") private var fontStyleRaw: String = KernoFontStyle.sans.rawValue
    @AppStorage("kerno.fontSize") private var fontSize: Double = 16

    init() {
        let sync = SyncEngine(provider: LocalOnlySyncProvider())
        _syncEngine = StateObject(wrappedValue: sync)
        _store = StateObject(wrappedValue: WorkspaceStore(syncEngine: sync))
    }

    private var themePref: KernoThemePreference {
        KernoThemePreference(rawValue: themePrefRaw) ?? .system
    }

    var body: some Scene {
        WindowGroup {
            ContentView(
                themePrefRaw: $themePrefRaw,
                fontStyleRaw: $fontStyleRaw,
                fontSize: $fontSize
            )
            .environmentObject(store)
            .environmentObject(syncEngine)
            .preferredColorScheme(themePref.colorScheme)
            .onAppear {
                themePref.applyToWindows()
            }
            .onChange(of: themePrefRaw) { _, newValue in
                (KernoThemePreference(rawValue: newValue) ?? .system).applyToWindows()
            }
            .onOpenURL { url in
                store.importExternalURL(url)
            }
            .task {
                await syncEngine.refreshAccountState()
            }
        }
    }
}

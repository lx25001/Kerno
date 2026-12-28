import SwiftUI

struct SettingsView: View {
    @EnvironmentObject private var store: WorkspaceStore
    @EnvironmentObject private var syncEngine: SyncEngine
    @Environment(\.dismiss) private var dismiss

    @Binding var themePrefRaw: String
    @Binding var fontStyleRaw: String
    @Binding var fontSize: Double

    @State private var syncEnabledDraft = false
    @State private var serverURLDraft = "http://127.0.0.1:8787"
    @State private var tokenDraft = ""

    var body: some View {
        NavigationStack {
            Form {
                Section("外观与排版") {
                    Picker("主题模式", selection: $themePrefRaw) {
                        ForEach(KernoThemePreference.allCases) { opt in
                            Text(opt.label).tag(opt.rawValue)
                        }
                    }

                    Picker("编辑器字体", selection: $fontStyleRaw) {
                        ForEach(KernoFontStyle.allCases) { opt in
                            Text(opt.label).tag(opt.rawValue)
                        }
                    }

                    HStack {
                        Text("字号 (\(Int(fontSize))pt)")
                        Slider(value: $fontSize, in: 13...24, step: 1)
                    }
                }

                Section {
                    Toggle("启用 Kerno Sync 跨设备同步", isOn: $syncEnabledDraft)

                    TextField("服务器地址 (http://...)", text: $serverURLDraft)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .keyboardType(.URL)

                    SecureField(
                        syncEngine.hasStoredToken ? "访问令牌已存入 Keychain（留空不改）" : "输入 KERNO_SYNC_TOKEN",
                        text: $tokenDraft
                    )

                    HStack {
                        Button("保存同步配置") {
                            syncEngine.configureCloudSync(
                                enabled: syncEnabledDraft,
                                url: serverURLDraft,
                                newToken: tokenDraft.isEmpty ? nil : tokenDraft
                            )
                            tokenDraft = ""
                            store.showToast("同步配置已保存（Token 已加密存至 Keychain）")
                        }
                        Spacer()
                        Button("立即同步") {
                            Task {
                                await syncEngine.syncNow(workspace: store)
                                if let err = syncEngine.lastError {
                                    store.showToast(err)
                                } else {
                                    store.showToast("同步完成")
                                }
                            }
                        }
                        .disabled(!syncEngine.syncEnabled || syncEngine.status == .syncing)
                    }

                    HStack {
                        Label("同步状态", systemImage: "arrow.triangle.2.circlepath")
                        Spacer()
                        Text(syncEngine.status.label)
                            .foregroundStyle(.secondary)
                    }
                    HStack {
                        Label("待同步队列 (Outbox)", systemImage: "tray.full")
                        Spacer()
                        Text("\(syncEngine.pendingOpsCount) 条记录")
                            .foregroundStyle(.secondary)
                    }
                    if let err = syncEngine.lastError {
                        Text(err)
                            .font(.caption)
                            .foregroundStyle(.red)
                    }

                    if !syncEngine.recentOutboxOps.isEmpty {
                        DisclosureGroup("查看最近变更队列") {
                            ForEach(syncEngine.recentOutboxOps) { op in
                                HStack {
                                    Text(op.kind.rawValue)
                                        .font(.caption.monospaced())
                                        .foregroundStyle(.secondary)
                                    Text(op.relativePath)
                                        .font(.caption)
                                        .lineLimit(1)
                                }
                            }
                            Button("清空本地测试队列", role: .destructive) {
                                syncEngine.clearOutbox()
                            }
                            .font(.caption)
                        }
                    }
                } header: {
                    Text("Kerno Sync 自主同步服务")
                } footer: {
                    Text("与桌面端共用同一套 Kerno Sync v1 协议；访问令牌加密保存在 iOS Keychain，冲突文件自动另存副本不覆盖本地编辑。")
                }

                Section("关于 Kerno iOS") {
                    HStack {
                        Text("版本")
                        Spacer()
                        Text("0.1.3")
                            .foregroundStyle(.secondary)
                    }
                }
            }
            .navigationTitle("设置")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("完成") { dismiss() }
                }
            }
        }
        .onAppear {
            syncEnabledDraft = syncEngine.syncEnabled
            serverURLDraft = syncEngine.serverURL
        }
        .onChange(of: themePrefRaw) { _, newValue in
            (KernoThemePreference(rawValue: newValue) ?? .system).applyToWindows()
        }
    }
}

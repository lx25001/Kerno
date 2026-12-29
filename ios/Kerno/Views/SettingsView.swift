import SwiftUI

struct SettingsView: View {
    @EnvironmentObject private var store: WorkspaceStore
    @EnvironmentObject private var syncEngine: SyncEngine
    @Environment(\.dismiss) private var dismiss

    @Binding var themePrefRaw: String
    @Binding var fontStyleRaw: String
    @Binding var fontSize: Double

    @State private var syncEnabledDraft = false
    @State private var serverURLDraft = SyncEngine.defaultServerURL
    @State private var tokenDraft = ""
    @State private var e2eeDraft = ""
    @State private var clearE2eeDraft = false
    @State private var testingConnection = false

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

                    SecureField(
                        syncEngine.hasE2EEPassphrase && !clearE2eeDraft
                            ? "端到端加密口令已启用（留空不改）"
                            : "端到端加密口令 (可选，AES-256-GCM)",
                        text: $e2eeDraft
                    )
                    .disabled(clearE2eeDraft)

                    if syncEngine.hasE2EEPassphrase {
                        Toggle("保存时清除端到端加密口令", isOn: $clearE2eeDraft)
                            .font(.caption)
                    }

                    HStack {
                        Button("测试连接") {
                            testingConnection = true
                            Task {
                                let msg = await syncEngine.testConnection(
                                    url: serverURLDraft,
                                    tokenOverride: tokenDraft.isEmpty ? nil : tokenDraft
                                )
                                testingConnection = false
                                store.showToast(msg)
                            }
                        }
                        .disabled(testingConnection)
                        Spacer()
                        Button("保存配置") {
                            syncEngine.configureCloudSync(
                                enabled: syncEnabledDraft,
                                url: serverURLDraft,
                                newToken: tokenDraft.isEmpty ? nil : tokenDraft,
                                newPassphrase: e2eeDraft.isEmpty ? nil : e2eeDraft,
                                clearPassphrase: clearE2eeDraft
                            )
                            tokenDraft = ""
                            e2eeDraft = ""
                            clearE2eeDraft = false
                            store.showToast("同步配置已保存（凭据已加密存至 Keychain）")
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
                        Label("端到端加密 (E2EE)", systemImage: "lock.shield")
                        Spacer()
                        Text(syncEngine.hasE2EEPassphrase ? "已开启" : "未开启")
                            .foregroundStyle(syncEngine.hasE2EEPassphrase ? .green : .secondary)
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

                    if !syncEngine.devices.isEmpty {
                        DisclosureGroup("已授权设备 (\(syncEngine.devices.count))") {
                            ForEach(syncEngine.devices) { dev in
                                let isSelf = dev.device_id == syncEngine.deviceID
                                HStack {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text("\(dev.device_name)\(isSelf ? "（本机）" : "")")
                                            .font(.subheadline)
                                        Text(dev.device_id)
                                            .font(.caption2.monospaced())
                                            .foregroundStyle(.secondary)
                                    }
                                    Spacer()
                                    if dev.revoked {
                                        Text("已撤销")
                                            .font(.caption)
                                            .foregroundStyle(.red)
                                    } else if !isSelf {
                                        Button("撤销", role: .destructive) {
                                            Task {
                                                await syncEngine.revokeDevice(dev.device_id)
                                            }
                                        }
                                        .font(.caption)
                                    }
                                }
                            }
                        }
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
                    Text("与桌面端共用 Kerno Sync v1 协议，支持 AES-256-GCM 端到端加密、图片附件同步、大文件分块断点续传及防重放保护。")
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
            clearE2eeDraft = false
            Task { await syncEngine.refreshDevices() }
        }
        .onChange(of: themePrefRaw) { _, newValue in
            (KernoThemePreference(rawValue: newValue) ?? .system).applyToWindows()
        }
    }
}

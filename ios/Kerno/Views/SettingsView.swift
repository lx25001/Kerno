import SwiftUI

struct SettingsView: View {
    @EnvironmentObject private var syncEngine: SyncEngine
    @Environment(\.dismiss) private var dismiss

    @Binding var themePrefRaw: String
    @Binding var fontStyleRaw: String
    @Binding var fontSize: Double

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
                    HStack {
                        Label("当前后端", systemImage: "icloud")
                        Spacer()
                        Text(syncEngine.providerDisplayName)
                            .foregroundStyle(.secondary)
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
                    Text("同步服务（已预埋接口）")
                } footer: {
                    Text("所有笔记默认以纯 Markdown 保存在本地沙盒并记录离线变更队列。后续确定同步后端（iCloud / WebDAV / 自建服务等）后，只需实现 SyncProvider 即可无损接入。")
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
        .preferredColorScheme((KernoThemePreference(rawValue: themePrefRaw) ?? .system).colorScheme)
        .onChange(of: themePrefRaw) { _, newValue in
            (KernoThemePreference(rawValue: newValue) ?? .system).applyToWindows()
        }
    }
}

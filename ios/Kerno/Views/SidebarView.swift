import SwiftUI

struct SidebarView: View {
    @EnvironmentObject private var store: WorkspaceStore
    @EnvironmentObject private var syncEngine: SyncEngine
    @Environment(\.colorScheme) private var colorScheme

    let onOpenSettings: () -> Void
    @State private var searchText = ""
    @State private var showNewFolderAlert = false
    @State private var newFolderName = ""
    @State private var showTrashSheet = false

    private var palette: KernoPalette {
        KernoPalette.forScheme(colorScheme)
    }

    private var rootDocs: [MarkdownDocument] {
        store.sortedDocuments.filter { $0.folderPath.isEmpty }
    }

    private var searchHits: [SearchHit] {
        store.rankedSearch(searchText)
    }

    var body: some View {
        List(selection: $store.selectedDocID) {
            if !searchText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                Section("相关性全文检索 (\(searchHits.count))") {
                    if searchHits.isEmpty {
                        Text("无匹配结果")
                            .foregroundStyle(palette.muted)
                    } else {
                        ForEach(searchHits) { hit in
                            NavigationLink(value: hit.docID) {
                                VStack(alignment: .leading, spacing: 4) {
                                    HStack {
                                        Text(hit.title)
                                            .font(.system(size: 15, weight: .medium))
                                            .foregroundStyle(palette.foreground)
                                        Spacer()
                                        Text("L\(hit.line)")
                                            .font(.caption2)
                                            .foregroundStyle(palette.muted)
                                    }
                                    Text(hit.snippet)
                                        .font(.caption)
                                        .foregroundStyle(palette.muted)
                                        .lineLimit(2)
                                }
                                .padding(.vertical, 2)
                            }
                            .listRowBackground(palette.sidebar)
                        }
                    }
                }
            } else {
                // Root folder documents
                Section {
                    ForEach(rootDocs) { doc in
                        docRow(doc)
                    }
                    .onDelete { offsets in
                        for idx in offsets {
                            store.deleteDocument(rootDocs[idx])
                        }
                    }
                } header: {
                    HStack {
                        Text("本地工作区 (\(store.documents.count))")
                        Spacer()
                        syncBadge
                    }
                    .font(.caption)
                    .foregroundStyle(palette.muted)
                }

                // Subfolders
                ForEach(store.folders, id: \.self) { folder in
                    let docsInFolder = store.sortedDocuments.filter { $0.folderPath == folder }
                    Section {
                        if docsInFolder.isEmpty {
                            Text("空文件夹")
                                .font(.caption)
                                .foregroundStyle(palette.muted)
                                .listRowBackground(palette.sidebar)
                        } else {
                            ForEach(docsInFolder) { doc in
                                docRow(doc)
                            }
                            .onDelete { offsets in
                                for idx in offsets {
                                    store.deleteDocument(docsInFolder[idx])
                                }
                            }
                        }
                    } header: {
                        HStack {
                            Label(folder, systemImage: "folder")
                            Spacer()
                            Button {
                                _ = store.createDocument(inFolder: folder)
                            } label: {
                                Image(systemName: "plus")
                                    .font(.caption)
                            }
                        }
                        .font(.caption)
                        .foregroundStyle(palette.muted)
                    }
                }

                // Trash entry
                if !store.trashedItems.isEmpty {
                    Section {
                        Button {
                            showTrashSheet = true
                        } label: {
                            HStack {
                                Label("最近删除", systemImage: "trash")
                                    .foregroundStyle(palette.muted)
                                Spacer()
                                Text("\(store.trashedItems.count)")
                                    .font(.caption)
                                    .foregroundStyle(palette.muted)
                            }
                        }
                        .listRowBackground(palette.sidebar)
                    }
                }
            }
        }
        .scrollContentBackground(.hidden)
        .background(palette.sidebar)
        .searchable(text: $searchText, prompt: "支持多词相关性全文搜索…")
        .navigationTitle("Kerno")
        .toolbar {
            ToolbarItem(placement: .topBarLeading) {
                Button(action: onOpenSettings) {
                    Image(systemName: "gearshape")
                }
                .accessibilityLabel("设置")
            }
            ToolbarItemGroup(placement: .topBarTrailing) {
                Menu {
                    Picker("排序方式", selection: $store.sortOrder) {
                        ForEach(WorkspaceSortOrder.allCases) { order in
                            Text(order.label).tag(order)
                        }
                    }
                    Divider()
                    Button {
                        newFolderName = ""
                        showNewFolderAlert = true
                    } label: {
                        Label("新建文件夹", systemImage: "folder.badge.plus")
                    }
                    Button {
                        showTrashSheet = true
                    } label: {
                        Label("最近删除 (\(store.trashedItems.count))", systemImage: "trash")
                    }
                } label: {
                    Image(systemName: "ellipsis.circle")
                }

                Button {
                    _ = store.createDocument()
                } label: {
                    Image(systemName: "square.and.pencil")
                }
                .accessibilityLabel("新建笔记")
            }
        }
        .alert("新建文件夹", isPresented: $showNewFolderAlert) {
            TextField("文件夹名称", text: $newFolderName)
            Button("取消", role: .cancel) {}
            Button("创建") {
                store.createFolder(named: newFolderName)
            }
        }
        .sheet(isPresented: $showTrashSheet) {
            trashSheet
        }
    }

    private func docRow(_ doc: MarkdownDocument) -> some View {
        NavigationLink(value: doc.id) {
            VStack(alignment: .leading, spacing: 4) {
                Text(doc.title)
                    .font(.system(size: 15, weight: .medium))
                    .foregroundStyle(palette.foreground)
                    .lineLimit(1)
                HStack(spacing: 8) {
                    Text("\(doc.stats.words) 字")
                    Text("·")
                    Text(doc.updatedAt, style: .relative)
                }
                .font(.caption)
                .foregroundStyle(palette.muted)
            }
            .padding(.vertical, 3)
        }
        .listRowBackground(palette.sidebar)
    }

    private var trashSheet: some View {
        NavigationStack {
            List {
                if store.trashedItems.isEmpty {
                    Text("最近删除为空")
                        .foregroundStyle(palette.muted)
                } else {
                    ForEach(store.trashedItems) { item in
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(item.fileName)
                                    .font(.subheadline)
                                Text(item.deletedAt, style: .relative)
                                    .font(.caption)
                                    .foregroundStyle(palette.muted)
                            }
                            Spacer()
                            Button("恢复") {
                                store.restoreTrashed(item)
                            }
                            .buttonStyle(.bordered)
                        }
                    }
                }
            }
            .navigationTitle("最近删除")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    if !store.trashedItems.isEmpty {
                        Button("清空", role: .destructive) {
                            store.emptyTrash()
                        }
                    }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button("完成") { showTrashSheet = false }
                }
            }
        }
    }

    private var syncBadge: some View {
        HStack(spacing: 5) {
            Circle()
                .fill(syncDotColor)
                .frame(width: 7, height: 7)
            Text(syncEngine.status.label)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 3)
        .background(palette.codeBackground)
        .clipShape(Capsule())
    }

    private var syncDotColor: Color {
        switch syncEngine.status {
        case .localOnly: return palette.muted
        case .synced: return .green
        case .pendingPush, .syncing: return palette.accent
        case .conflict: return .orange
        case .offline: return .gray
        }
    }
}

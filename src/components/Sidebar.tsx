import { useEffect, useState } from "react";
import {
  ArrowDownLeft,
  ArrowUpRight,
  ChevronDown,
  ChevronRight,
  FilePlus2,
  FileText,
  Folder,
  FolderOpen,
  FolderPlus,
  GitBranch,
  GitCommitHorizontal,
  Link2,
  ListTree,
  Pencil,
  RefreshCw,
  Search,
  Trash2,
} from "lucide-react";
import {
  analyzeLinks,
  confirmAction,
  createDocument,
  createFolder,
  deleteDocument,
  gitFileDiff,
  gitFileHistory,
  gitQuickSnapshot,
  renameDocument,
  searchInWorkspace,
} from "../lib/tauri";
import type {
  DocLinks,
  FileNode,
  GitStatusInfo,
  HeadingItem,
  SearchMatch,
} from "../types";

type SidebarTab = "outline" | "files" | "search" | "links" | "git";

interface SidebarProps {
  open: boolean;
  width: number;
  outline: HeadingItem[];
  activeLine: number;
  onJumpToLine: (line: number) => void;
  workspaceRoot: string | null;
  fileTree: FileNode[];
  activeFilePath: string | null;
  activeContent: string;
  onOpenFolder: () => void;
  onRefreshFolder: () => void;
  onSelectFile: (path: string, line?: number) => void;
  onOpenWikiLink: (target: string) => void;
  onFileRenamed: (oldPath: string, newPath: string) => void;
  onFileDeleted: (path: string) => void;
  onNotify: (msg: string) => void;
}

function FileTreeItem({
  node,
  depth,
  activeFilePath,
  onSelectFile,
  onRefresh,
  onFileRenamed,
  onFileDeleted,
  onNotify,
}: {
  node: FileNode;
  depth: number;
  activeFilePath: string | null;
  onSelectFile: (path: string) => void;
  onRefresh: () => void;
  onFileRenamed: (oldPath: string, newPath: string) => void;
  onFileDeleted: (path: string) => void;
  onNotify: (msg: string) => void;
}) {
  const [expanded, setExpanded] = useState(depth < 1);
  const [renaming, setRenaming] = useState(false);
  const [draftName, setDraftName] = useState(node.name);
  const isActive = !node.is_dir && activeFilePath === node.path;

  const submitRename = async (e: React.FormEvent) => {
    e.preventDefault();
    const next = draftName.trim();
    if (!next || next === node.name) {
      setRenaming(false);
      return;
    }
    try {
      const newPath = await renameDocument(node.path, next);
      setRenaming(false);
      onFileRenamed(node.path, newPath);
      onRefresh();
    } catch (err) {
      onNotify(String(err));
      setRenaming(false);
    }
  };

  const handleDelete = async (e: React.MouseEvent) => {
    e.stopPropagation();
    const kindLabel = node.is_dir ? "文件夹及其全部内容" : "文件";
    const ok = await confirmAction(
      `确定要永久删除${kindLabel}「${node.name}」吗？此操作无法撤销。`,
      "确认删除"
    );
    if (!ok) return;
    try {
      await deleteDocument(node.path);
      onFileDeleted(node.path);
      onRefresh();
      onNotify(`已删除 ${node.name}`);
    } catch (err) {
      onNotify(String(err));
    }
  };

  return (
    <div>
      {renaming ? (
        <form
          className="kerno-inline-rename"
          style={{ paddingLeft: `${12 + depth * 14}px` }}
          onSubmit={submitRename}
        >
          <input
            autoFocus
            value={draftName}
            onChange={(e) => setDraftName(e.target.value)}
            onBlur={() => setRenaming(false)}
            onKeyDown={(e) => {
              if (e.key === "Escape") setRenaming(false);
            }}
          />
        </form>
      ) : (
        <div
          className={`kerno-tree-row ${isActive ? "is-active" : ""}`}
          style={{ paddingLeft: `${12 + depth * 14}px` }}
          onClick={() => {
            if (node.is_dir) {
              setExpanded((v) => !v);
            } else {
              onSelectFile(node.path);
            }
          }}
          title={node.path}
        >
          <span className="kerno-tree-icon">
            {node.is_dir ? (
              expanded ? (
                <ChevronDown size={13} />
              ) : (
                <ChevronRight size={13} />
              )
            ) : (
              <FileText size={13} />
            )}
          </span>
          {node.is_dir && (
            <Folder size={13} className="kerno-tree-folder-icon" />
          )}
          <span className="kerno-tree-label">{node.name}</span>
          <span className="kerno-tree-actions">
            <button
              className="kerno-tree-action-btn"
              onClick={(e) => {
                e.stopPropagation();
                setDraftName(node.name);
                setRenaming(true);
              }}
              title="重命名"
            >
              <Pencil size={11} />
            </button>
            <button
              className="kerno-tree-action-btn is-danger"
              onClick={handleDelete}
              title="删除"
            >
              <Trash2 size={11} />
            </button>
          </span>
        </div>
      )}
      {node.is_dir && expanded && node.children.length > 0 && (
        <div>
          {node.children.map((child) => (
            <FileTreeItem
              key={child.path}
              node={child}
              depth={depth + 1}
              activeFilePath={activeFilePath}
              onSelectFile={onSelectFile}
              onRefresh={onRefresh}
              onFileRenamed={onFileRenamed}
              onFileDeleted={onFileDeleted}
              onNotify={onNotify}
            />
          ))}
        </div>
      )}
    </div>
  );
}

export function Sidebar({
  open,
  width,
  outline,
  activeLine,
  onJumpToLine,
  workspaceRoot,
  fileTree,
  activeFilePath,
  activeContent,
  onOpenFolder,
  onRefreshFolder,
  onSelectFile,
  onOpenWikiLink,
  onFileRenamed,
  onFileDeleted,
  onNotify,
}: SidebarProps) {
  const [tab, setTab] = useState<SidebarTab>("outline");
  const [query, setQuery] = useState("");
  const [matches, setMatches] = useState<SearchMatch[]>([]);
  const [creatingKind, setCreatingKind] = useState<"file" | "folder" | null>(null);
  const [newItemName, setNewItemName] = useState("");

  // Knowledge base links
  const [links, setLinks] = useState<DocLinks>({ outgoing: [], backlinks: [] });

  // Git history & diff
  const [gitInfo, setGitInfo] = useState<GitStatusInfo | null>(null);
  const [commitMsg, setCommitMsg] = useState("");
  const [diffText, setDiffText] = useState<string | null>(null);
  const [diffTitle, setDiffTitle] = useState<string>("");

  // Ranked workspace search
  useEffect(() => {
    if (tab !== "search" || !workspaceRoot || !query.trim()) {
      setMatches([]);
      return;
    }
    let alive = true;
    const timer = window.setTimeout(() => {
      searchInWorkspace(workspaceRoot, query).then((res) => {
        if (alive) setMatches(res);
      });
    }, 120);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [tab, workspaceRoot, query]);

  // Bi-directional links analysis
  useEffect(() => {
    if (tab !== "links") return;
    let alive = true;
    const timer = window.setTimeout(() => {
      analyzeLinks(workspaceRoot || "", activeFilePath, activeContent).then((res) => {
        if (alive) setLinks(res);
      });
    }, 150);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [tab, workspaceRoot, activeFilePath, activeContent]);

  // Git history loader
  const refreshGit = () => {
    if (!activeFilePath) {
      setGitInfo(null);
      return;
    }
    gitFileHistory(activeFilePath).then((info) => setGitInfo(info));
  };

  useEffect(() => {
    if (tab !== "git") return;
    setDiffText(null);
    refreshGit();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tab, activeFilePath]);

  if (!open) return null;

  const handleCreateItem = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!workspaceRoot || !newItemName.trim() || !creatingKind) return;
    try {
      if (creatingKind === "file") {
        const created = await createDocument(workspaceRoot, newItemName.trim());
        setNewItemName("");
        setCreatingKind(null);
        onRefreshFolder();
        onSelectFile(created);
      } else {
        await createFolder(workspaceRoot, newItemName.trim());
        setNewItemName("");
        setCreatingKind(null);
        onRefreshFolder();
      }
    } catch (err) {
      onNotify(String(err));
    }
  };

  const handleSnapshot = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!activeFilePath) return;
    try {
      const res = await gitQuickSnapshot(activeFilePath, commitMsg);
      setCommitMsg("");
      onNotify(res);
      refreshGit();
    } catch (err) {
      onNotify(String(err));
    }
  };

  const handleViewDiff = async (hash: string | null, label: string) => {
    if (!activeFilePath) return;
    try {
      const d = await gitFileDiff(activeFilePath, hash);
      setDiffTitle(label);
      setDiffText(d);
    } catch (err) {
      onNotify(String(err));
    }
  };

  const folderName = workspaceRoot
    ? workspaceRoot.split(/[/\\]/).filter(Boolean).pop() || workspaceRoot
    : null;

  return (
    <aside className="kerno-sidebar" style={{ width: `${width}px` }}>
      <div className="kerno-sidebar-tabs is-five">
        <button
          className={`kerno-sidebar-tab ${tab === "outline" ? "is-active" : ""}`}
          onClick={() => setTab("outline")}
          title="大纲"
        >
          <ListTree size={14} />
        </button>
        <button
          className={`kerno-sidebar-tab ${tab === "files" ? "is-active" : ""}`}
          onClick={() => setTab("files")}
          title="工作区文件"
        >
          <FolderOpen size={14} />
        </button>
        <button
          className={`kerno-sidebar-tab ${tab === "search" ? "is-active" : ""}`}
          onClick={() => setTab("search")}
          title="全文搜索"
        >
          <Search size={14} />
        </button>
        <button
          className={`kerno-sidebar-tab ${tab === "links" ? "is-active" : ""}`}
          onClick={() => setTab("links")}
          title="双向链接"
        >
          <Link2 size={14} />
        </button>
        <button
          className={`kerno-sidebar-tab ${tab === "git" ? "is-active" : ""}`}
          onClick={() => setTab("git")}
          title="Git 历史与快照"
        >
          <GitBranch size={14} />
        </button>
      </div>

      <div className="kerno-sidebar-body">
        {tab === "outline" && (
          <div className="kerno-outline-list">
            {outline.length === 0 ? (
              <div className="kerno-empty-hint">
                文档暂无标题
                <br />
                <span>输入 # 开始创建大纲</span>
              </div>
            ) : (
              (() => {
                let activeIdx = -1;
                for (let i = 0; i < outline.length; i++) {
                  if (outline[i].line <= activeLine) activeIdx = i;
                }
                return outline.map((h, idx) => (
                  <button
                    key={`${h.line}-${idx}`}
                    className={`kerno-outline-item level-${h.level} ${
                      idx === activeIdx ? "is-active" : ""
                    }`}
                    style={{ paddingLeft: `${10 + (h.level - 1) * 12}px` }}
                    onClick={() => onJumpToLine(h.line)}
                    title={`第 ${h.line} 行`}
                  >
                    {h.text}
                  </button>
                ));
              })()
            )}
          </div>
        )}

        {tab === "files" && (
          <div className="kerno-files-panel">
            {!workspaceRoot ? (
              <div className="kerno-empty-hint">
                未打开文件夹
                <button className="kerno-primary-btn" onClick={onOpenFolder}>
                  打开工作区目录
                </button>
              </div>
            ) : (
              <>
                <div className="kerno-workspace-header">
                  <span className="kerno-workspace-name" title={workspaceRoot}>
                    {folderName}
                  </span>
                  <div className="kerno-workspace-actions">
                    <button
                      className="kerno-icon-btn"
                      onClick={() =>
                        setCreatingKind((v) => (v === "file" ? null : "file"))
                      }
                      title="新建 Markdown 文件"
                    >
                      <FilePlus2 size={14} />
                    </button>
                    <button
                      className="kerno-icon-btn"
                      onClick={() =>
                        setCreatingKind((v) => (v === "folder" ? null : "folder"))
                      }
                      title="新建文件夹"
                    >
                      <FolderPlus size={14} />
                    </button>
                    <button
                      className="kerno-icon-btn"
                      onClick={onRefreshFolder}
                      title="刷新目录"
                    >
                      <RefreshCw size={13} />
                    </button>
                    <button
                      className="kerno-icon-btn"
                      onClick={onOpenFolder}
                      title="切换文件夹"
                    >
                      <FolderOpen size={14} />
                    </button>
                  </div>
                </div>

                {creatingKind && (
                  <form className="kerno-new-file-form" onSubmit={handleCreateItem}>
                    <input
                      autoFocus
                      type="text"
                      value={newItemName}
                      onChange={(e) => setNewItemName(e.target.value)}
                      placeholder={
                        creatingKind === "file"
                          ? "输入文件名，如 notes.md"
                          : "输入文件夹名"
                      }
                      onKeyDown={(e) => {
                        if (e.key === "Escape") setCreatingKind(null);
                      }}
                    />
                  </form>
                )}

                <div className="kerno-tree">
                  {fileTree.length === 0 ? (
                    <div className="kerno-empty-hint">目录内暂无 Markdown 文件</div>
                  ) : (
                    fileTree.map((node) => (
                      <FileTreeItem
                        key={node.path}
                        node={node}
                        depth={0}
                        activeFilePath={activeFilePath}
                        onSelectFile={(p) => onSelectFile(p)}
                        onRefresh={onRefreshFolder}
                        onFileRenamed={onFileRenamed}
                        onFileDeleted={onFileDeleted}
                        onNotify={onNotify}
                      />
                    ))
                  )}
                </div>
              </>
            )}
          </div>
        )}

        {tab === "search" && (
          <div className="kerno-search-panel">
            {!workspaceRoot ? (
              <div className="kerno-empty-hint">
                请先打开文件夹以启用全文搜索
                <button className="kerno-primary-btn" onClick={onOpenFolder}>
                  打开文件夹
                </button>
              </div>
            ) : (
              <>
                <div className="kerno-search-box">
                  <Search size={13} />
                  <input
                    type="text"
                    value={query}
                    onChange={(e) => setQuery(e.target.value)}
                    placeholder="支持多词相关性搜索…"
                  />
                </div>
                <div className="kerno-search-results">
                  {query.trim() && matches.length === 0 && (
                    <div className="kerno-empty-hint">无匹配结果</div>
                  )}
                  {matches.map((m, idx) => (
                    <button
                      key={`${m.path}-${m.line}-${idx}`}
                      className="kerno-search-item"
                      onClick={() => onSelectFile(m.path, m.line)}
                    >
                      <div className="kerno-search-meta">
                        <span>{m.name}</span>
                        <span>L{m.line}</span>
                      </div>
                      <div className="kerno-search-snippet">{m.snippet}</div>
                    </button>
                  ))}
                </div>
              </>
            )}
          </div>
        )}

        {tab === "links" && (
          <div className="kerno-links-panel">
            <div className="kerno-section-title">
              <ArrowUpRight size={13} />
              <span>出链 ({links.outgoing.length})</span>
            </div>
            {links.outgoing.length === 0 ? (
              <div className="kerno-mini-empty">
                在正文中输入 <code>[[笔记名]]</code> 创建双向链接
              </div>
            ) : (
              links.outgoing.map((item) => (
                <button
                  key={item.target}
                  className="kerno-link-item"
                  onClick={() =>
                    item.resolved_path
                      ? onSelectFile(item.resolved_path)
                      : onOpenWikiLink(item.target)
                  }
                >
                  <span>{item.alias || item.target}</span>
                  <span className="kerno-link-badge">
                    {item.resolved_path ? "打开" : "新建"}
                  </span>
                </button>
              ))
            )}

            <div className="kerno-section-title" style={{ marginTop: 14 }}>
              <ArrowDownLeft size={13} />
              <span>反向链接 ({links.backlinks.length})</span>
            </div>
            {!workspaceRoot ? (
              <div className="kerno-mini-empty">打开工作区文件夹后自动扫描反链</div>
            ) : links.backlinks.length === 0 ? (
              <div className="kerno-mini-empty">暂无其他文档链接到当前文档</div>
            ) : (
              links.backlinks.map((bl, idx) => (
                <button
                  key={`${bl.source_path}-${bl.line}-${idx}`}
                  className="kerno-search-item"
                  onClick={() => onSelectFile(bl.source_path, bl.line)}
                >
                  <div className="kerno-search-meta">
                    <span>{bl.source_name}</span>
                    <span>L{bl.line}</span>
                  </div>
                  <div className="kerno-search-snippet">{bl.snippet}</div>
                </button>
              ))
            )}
          </div>
        )}

        {tab === "git" && (
          <div className="kerno-git-panel">
            {!activeFilePath ? (
              <div className="kerno-empty-hint">请先保存或打开本地文档以查看 Git 历史</div>
            ) : !gitInfo?.is_repo ? (
              <div className="kerno-empty-hint">当前文件不在 Git 仓库中</div>
            ) : (
              <>
                <div className="kerno-git-header">
                  <span className="kerno-git-branch">
                    <GitBranch size={13} />
                    <span>{gitInfo.branch}</span>
                  </span>
                  <button
                    className="kerno-icon-btn"
                    onClick={refreshGit}
                    title="刷新 Git 状态"
                  >
                    <RefreshCw size={12} />
                  </button>
                </div>

                {gitInfo.dirty && (
                  <form className="kerno-git-snapshot" onSubmit={handleSnapshot}>
                    <input
                      type="text"
                      value={commitMsg}
                      onChange={(e) => setCommitMsg(e.target.value)}
                      placeholder="快照说明（留空自动生成）"
                    />
                    <div className="kerno-git-snapshot-actions">
                      <button type="submit" className="kerno-primary-btn">
                        快速快照提交
                      </button>
                      <button
                        type="button"
                        className="kerno-status-pill"
                        onClick={() => handleViewDiff(null, "未提交变更")}
                      >
                        查看 Diff
                      </button>
                    </div>
                  </form>
                )}

                {diffText && (
                  <div className="kerno-diff-box">
                    <div className="kerno-diff-header">
                      <span>{diffTitle}</span>
                      <button
                        className="kerno-status-pill"
                        onClick={() => setDiffText(null)}
                      >
                        关闭
                      </button>
                    </div>
                    <pre className="kerno-diff-pre">{diffText}</pre>
                  </div>
                )}

                <div className="kerno-section-title" style={{ marginTop: 10 }}>
                  <GitCommitHorizontal size={13} />
                  <span>提交历史 ({gitInfo.commits.length})</span>
                </div>
                {gitInfo.commits.length === 0 ? (
                  <div className="kerno-mini-empty">该文件暂无提交记录</div>
                ) : (
                  gitInfo.commits.map((c) => (
                    <button
                      key={c.hash}
                      className="kerno-search-item"
                      onClick={() =>
                        handleViewDiff(c.hash, `${c.short_hash} · ${c.date}`)
                      }
                    >
                      <div className="kerno-search-meta">
                        <span>{c.short_hash}</span>
                        <span>{c.date}</span>
                      </div>
                      <div className="kerno-search-snippet">{c.message}</div>
                    </button>
                  ))
                )}
              </>
            )}
          </div>
        )}
      </div>
    </aside>
  );
}

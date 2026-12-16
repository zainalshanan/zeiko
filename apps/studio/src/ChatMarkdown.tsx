import React, { useMemo, useState } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  Check,
  Copy,
  ExternalLink,
  Eye,
  File,
  FileCode2,
  FileText,
  Film,
  FolderOpen,
  Image as ImageIcon,
  Music,
} from "lucide-react";
import {
  resolveInlineCodeFileTarget,
  resolveMarkdownHrefTarget,
  resolveMarkdownImageSrc,
  type LocalFileKind,
  type ResolvedLocalPath,
} from "./markdownLinks";

export interface ChatMarkdownProps {
  text: string;
  apiBase?: string;
  projectName?: string;
  onPreviewFile?: (path: string, line?: number) => void;
  onRevealPath?: (path: string) => void;
  className?: string;
}

function fileKindIcon(kind: LocalFileKind) {
  switch (kind) {
    case "folder":
      return <FolderOpen size={12} />;
    case "video":
      return <Film size={12} />;
    case "audio":
      return <Music size={12} />;
    case "image":
      return <ImageIcon size={12} />;
    case "text":
      return <FileCode2 size={12} />;
    case "pdf":
      return <FileText size={12} />;
    default:
      return <File size={12} />;
  }
}

const LocalFileChip: React.FC<{
  target: ResolvedLocalPath;
  label?: React.ReactNode;
  onPreviewFile?: (path: string, line?: number) => void;
  onRevealPath?: (path: string) => void;
}> = ({ target, label, onPreviewFile, onRevealPath }) => {
  const handlePrimaryClick = (e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const wantReveal = e.metaKey || e.ctrlKey || target.isFolder;
    if (wantReveal && onRevealPath) {
      onRevealPath(target.path);
    } else if (onPreviewFile) {
      onPreviewFile(target.path, target.line);
    } else if (onRevealPath) {
      onRevealPath(target.path);
    }
  };

  const handleSecondaryClick = (e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (target.isFolder) {
      onPreviewFile?.(target.path);
    } else {
      onRevealPath?.(target.path);
    }
  };

  const title = target.isFolder
    ? `${target.path} — Click to open folder`
    : `${target.path} — Click to preview (Ctrl+Click or folder icon to reveal)`;

  return (
    <span className={`md-file-chip kind-${target.kind}`}>
      <button type="button" className="md-file-chip-main" onClick={handlePrimaryClick} title={title}>
        <span className="md-file-chip-icon">{fileKindIcon(target.kind)}</span>
        <span className="md-file-chip-label">{label ?? target.displayLabel}</span>
      </button>
      {(target.isFolder ? Boolean(onPreviewFile) : Boolean(onRevealPath)) && (
        <button
          type="button"
          className="md-file-chip-action"
          onClick={handleSecondaryClick}
          title={target.isFolder ? `Browse ${target.path} in Cutroom` : `Show ${target.path} in folder`}
          aria-label={target.isFolder ? `Browse ${target.path}` : `Show ${target.path} in folder`}
        >
          {target.isFolder ? <Eye size={11} /> : <FolderOpen size={11} />}
        </button>
      )}
    </span>
  );
};

const CodeBlock: React.FC<{ language?: string; code: string }> = ({ language, code }) => {
  const [copied, setCopied] = useState(false);
  const copy = () => {
    navigator.clipboard?.writeText(code).catch(() => {});
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1500);
  };
  return (
    <div className="md-code-block">
      <div className="md-code-head">
        <span className="md-code-lang">{language || "text"}</span>
        <button type="button" className="md-code-copy" onClick={copy} title="Copy code">
          {copied ? <Check size={12} /> : <Copy size={12} />}
          {copied ? "Copied" : "Copy"}
        </button>
      </div>
      <pre className="md-code-pre">
        <code>{code}</code>
      </pre>
    </div>
  );
};

export const ChatMarkdown: React.FC<ChatMarkdownProps> = React.memo(
  ({ text, apiBase = "", projectName = "", onPreviewFile, onRevealPath, className }) => {
    const components = useMemo<Components>(
      () => ({
        a({ href, children }) {
          const local = resolveMarkdownHrefTarget(href);
          if (local && (onPreviewFile || onRevealPath)) {
            return (
              <LocalFileChip
                target={local}
                label={children}
                onPreviewFile={onPreviewFile}
                onRevealPath={onRevealPath}
              />
            );
          }
          return (
            <a className="md-ext-link" href={href} target="_blank" rel="noopener noreferrer">
              {children}
              <ExternalLink size={11} className="md-ext-icon" />
            </a>
          );
        },
        pre({ children }) {
          // Unwrap react-markdown's `<pre><code className="language-...">...</code></pre>` into our CodeBlock card
          const child = React.Children.toArray(children)[0];
          if (React.isValidElement(child)) {
            const props = child.props as { className?: string; children?: React.ReactNode };
            const rawCode = String(props.children ?? "").replace(/\n$/, "");
            const langMatch = (props.className ?? "").match(/language-([A-Za-z0-9_+-]+)/);
            return <CodeBlock language={langMatch?.[1]} code={rawCode} />;
          }
          return <pre className="md-code-pre">{children}</pre>;
        },
        code({ className: codeClass, children }) {
          const raw = String(children ?? "");
          // Fenced code blocks are handled in `pre` above; inline code arrives here without language-*
          if (!codeClass && !raw.includes("\n") && (onPreviewFile || onRevealPath)) {
            const local = resolveInlineCodeFileTarget(raw);
            if (local) {
              return (
                <LocalFileChip
                  target={local}
                  onPreviewFile={onPreviewFile}
                  onRevealPath={onRevealPath}
                />
              );
            }
          }
          return <code className={codeClass ? `md-inline-code ${codeClass}` : "md-inline-code"}>{children}</code>;
        },
        img({ src, alt }) {
          const resolvedSrc = resolveMarkdownImageSrc(src, apiBase, projectName);
          const localTarget = resolveMarkdownHrefTarget(src);
          return (
            <button
              type="button"
              className="md-img-btn"
              onClick={() => {
                if (localTarget && onPreviewFile) {
                  onPreviewFile(localTarget.path);
                } else if (resolvedSrc) {
                  window.open(resolvedSrc, "_blank", "noopener,noreferrer");
                }
              }}
              title={alt || src || "Preview image"}
            >
              <img className="md-img" src={resolvedSrc} alt={alt || ""} loading="lazy" />
            </button>
          );
        },
        table({ children }) {
          return (
            <div className="md-table-wrap">
              <table className="md-table">{children}</table>
            </div>
          );
        },
      }),
      [apiBase, projectName, onPreviewFile, onRevealPath]
    );

    return (
      <div className={className ? `chat-md ${className}` : "chat-md"}>
        <ReactMarkdown remarkPlugins={[remarkGfm]} components={components}>
          {text}
        </ReactMarkdown>
      </div>
    );
  }
);

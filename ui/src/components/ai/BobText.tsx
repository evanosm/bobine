import { useMemo } from "react";
import { type Block, type Inline, parseMarkdown } from "./markdown";

/**
 * Réponse de Bob mise en forme (sous-ensemble sûr du Markdown, `markdown.ts`) : des éléments React
 * construits à partir de nœuds texte, jamais de HTML interprété. Les messages de l'utilisateur
 * restent en texte brut.
 */
export function BobText({ text, className = "" }: { text: string; className?: string }) {
  const blocks = useMemo(() => parseMarkdown(text), [text]);
  return (
    <div className={`selectable flex flex-col gap-1.5 text-sm break-words ${className}`}>
      {blocks.map((block, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: blocs recalculés depuis le texte, sans id
        <BlockView key={i} block={block} />
      ))}
    </div>
  );
}

function BlockView({ block }: { block: Block }) {
  switch (block.kind) {
    case "heading":
      return (
        <p className="font-semibold">
          <Inlines nodes={block.content} />
        </p>
      );
    case "code":
      return (
        <pre className="overflow-x-auto rounded-sm bg-surface-raised px-2 py-1.5 font-mono text-2xs">
          {block.text}
        </pre>
      );
    case "list": {
      const items = block.items.map((item, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: éléments recalculés depuis le texte, sans id
        <li key={i}>
          <Inlines nodes={item} />
        </li>
      ));
      const listClass = "flex flex-col gap-0.5 pl-4 marker:text-fg-subtle";
      return block.ordered ? (
        <ol className={`list-decimal ${listClass}`} start={block.start}>
          {items}
        </ol>
      ) : (
        <ul className={`list-disc ${listClass}`}>{items}</ul>
      );
    }
    case "paragraph":
      return (
        <p>
          {block.lines.map((line, i) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: lignes recalculées depuis le texte, sans id
            <span key={i}>
              {i > 0 && <br />}
              <Inlines nodes={line} />
            </span>
          ))}
        </p>
      );
  }
}

function Inlines({ nodes }: { nodes: Inline[] }) {
  return nodes.map((node, i) => (
    // biome-ignore lint/suspicious/noArrayIndexKey: nœuds recalculés depuis le texte, sans id
    <InlineView key={i} node={node} />
  ));
}

function InlineView({ node }: { node: Inline }) {
  switch (node.kind) {
    case "text":
      return node.text;
    case "code":
      return (
        <code className="rounded-sm bg-surface-raised px-1 font-mono text-[0.92em]">
          {node.text}
        </code>
      );
    case "strong":
      return (
        <strong className="font-semibold">
          <Inlines nodes={node.children} />
        </strong>
      );
    case "em":
      return (
        <em>
          <Inlines nodes={node.children} />
        </em>
      );
  }
}

export default {
  names: ["local-hr-blank-lines", "blanks-around-hr"],
  description: "Horizontal rules (`---`) must be surrounded by blank lines",
  tags: ["hr", "whitespace"],
  parser: "micromark",
  function: function hrBlankLines(params, onError) {
    const { lines, parsers } = params;
    const hrs = [];
    const walk = (nodes) => {
      for (const node of nodes || []) {
        if (node.type === "thematicBreak") {
          hrs.push(node);
        }
        if (Array.isArray(node.children)) {
          walk(node.children);
        }
      }
    };
    walk(parsers.micromark.tokens);

    const blank = (lineNumber) =>
      lineNumber >= 1 && lineNumber <= lines.length && lines[lineNumber - 1].trim() === "";

    for (const hr of hrs) {
      const firstLine = hr.startLine;
      const lastLine = hr.endLine;
      if (firstLine > 1 && !blank(firstLine - 1)) {
        onError({
          lineNumber: firstLine,
          detail: "Horizontal rule must be preceded by a blank line",
          range: [1, lines[firstLine - 1].length],
          fixInfo: {
            editColumn: 1,
            editLine: firstLine,
            insertText: "\n",
          },
        });
      }
      if (lastLine < lines.length && !blank(lastLine + 1)) {
        onError({
          lineNumber: lastLine,
          detail: "Horizontal rule must be followed by a blank line",
          range: [1, lines[lastLine - 1].length],
          fixInfo: {
            editColumn: lines[lastLine - 1].length + 1,
            editLine: lastLine,
            insertText: "\n",
          },
        });
      }
    }
  },
};

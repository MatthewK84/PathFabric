/** A chart's numbers as text. */
export interface TableView {
  readonly head: readonly string[];
  readonly rows: readonly (readonly string[])[];
}

const MOST_ROWS = 24;

/** Evenly spaced rows, always with the first and the last. */
export function thin<T>(rows: readonly T[]): readonly T[] {
  if (rows.length <= MOST_ROWS) {
    return rows;
  }
  const gap = (rows.length - 1) / (MOST_ROWS - 1);
  return Array.from({ length: MOST_ROWS }, (_, i) => rows[Math.round(i * gap)]).filter(
    (row) => row !== undefined,
  );
}

function cell(tag: "td" | "th", text: string, scope?: "col" | "row"): HTMLTableCellElement {
  const made = document.createElement(tag);
  made.textContent = text;
  if (scope !== undefined) {
    made.scope = scope;
  }
  return made;
}

function line(cells: readonly HTMLTableCellElement[]): HTMLTableRowElement {
  const row = document.createElement("tr");
  row.append(...cells);
  return row;
}

/** The data behind a chart, folded away until someone asks for it. */
export class DataTable {
  readonly root = document.createElement("details");
  private readonly table = document.createElement("table");
  private view: () => TableView = () => ({ head: [], rows: [] });

  constructor(title: string) {
    const summary = document.createElement("summary");
    summary.textContent = "Show as a table";
    const label = document.createElement("span");
    label.className = "sr-only";
    label.textContent = `: ${title}`;
    summary.append(label);
    const scroller = document.createElement("div");
    scroller.className = "scroller";
    scroller.tabIndex = 0;
    scroller.setAttribute("role", "region");
    scroller.setAttribute("aria-label", `${title}, data`);
    scroller.append(this.table);
    this.root.append(summary, scroller);
    this.root.addEventListener("toggle", () => {
      this.fill();
    });
  }

  /** Take new data. It is written out only while the table is open. */
  update(view: () => TableView): void {
    this.view = view;
    this.fill();
  }

  private fill(): void {
    if (!this.root.open) {
      return;
    }
    const { head, rows } = this.view();
    const top = document.createElement("thead");
    top.append(line(head.map((text) => cell("th", text, "col"))));
    const body = document.createElement("tbody");
    body.append(
      ...rows.map(([first = "", ...rest]) =>
        line([cell("th", first, "row"), ...rest.map((text) => cell("td", text))]),
      ),
    );
    this.table.replaceChildren(top, body);
  }
}

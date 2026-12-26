// The Reports screen: net worth, spending by category and payee, and monthly cash flow.
import {
  esc,
  button,
  sectionHead,
  emptyState,
  loadingLine,
  errorState,
  note,
  dialogHtml
} from "./html.mjs";
import { formatCents, monthLabel, shortMonthLabel, shortDayLabel } from "./format.mjs";
import {
  defaultBarMonth,
  hasActivity,
  mergeSpending,
  ranked,
  trendPath
} from "./reports-model.mjs";

const PERIODS = [3, 6, 12, 24];
const PAGE = 50;

const select = (name, options, value, label) =>
  `<label class="jds-field"><span class="jds-sr-only">${esc(label)}</span><select class="jds-select" data-rpt="${name}" aria-label="${esc(label)}">${options.map(([v, l]) => `<option value="${esc(v)}"${String(v) === String(value) ? " selected" : ""}>${esc(l)}</option>`).join("")}</select></label>`;

function disclosure(id, title, open, inner) {
  return `<div class="fnm-disclosure"><button type="button" class="jds-btn jds-btn--quiet jds-btn--sm fnm-disclosure-head" data-act="rpt-toggle" data-id="${id}" aria-expanded="${open}">${esc(title)}<span class="jds-details__arrow" aria-hidden="true"></span></button>${open ? inner : ""}</div>`;
}

/** A chart with its highest and lowest amount on the left and its dates or months below. */
function chart(svg, hi, lo, below) {
  return `<div class="fnm-chart"><div class="fnm-chart__scale" aria-hidden="true"><span>${hi}</span><span>${lo}</span></div>${svg}${below}</div>`;
}

const chartDays = (points) => {
  const last = points.length - 1;
  return [...new Set([0, Math.round(last / 2), last])]
    .map((i) => `<span>${esc(shortDayLabel(points[i].date))}</span>`)
    .join("");
};

function trend(points, label, iso) {
  if (points.length < 2) return "";
  const w = 600;
  const h = 128;
  const cents = points.map((p) => p.totalCents);
  const hi = Math.max(...cents);
  const lo = Math.min(...cents);
  return chart(
    `<svg class="fnm-report-trend" viewBox="0 0 ${w} ${h}" preserveAspectRatio="none" role="img" aria-label="${esc(label)}"><path d="${trendPath(points, w, h)}" fill="none" stroke="var(--accent-fg)" stroke-width="2" vector-effect="non-scaling-stroke"/></svg>`,
    formatCents(hi, iso),
    hi === lo ? "" : formatCents(lo, iso),
    `<div class="fnm-chart__days" aria-hidden="true">${chartDays(points)}</div>`
  );
}

function netWorth(r, iso) {
  const n = r.net;
  if (r.netError)
    return errorState(
      "Net worth could not be loaded",
      button("Try again", { act: "rpt-reload", size: "md" })
    );
  if (!n) return loadingLine("Loading net worth");
  if (n.unavailableReason)
    return `${sectionHead("Net worth")}${note("warning", "Net worth needs review. A saved balance history does not add up.")}`;
  if (!n.points?.length)
    return `${sectionHead("Net worth")}${emptyState("No balance history in this period", "Add an opening balance or connect a bank in Accounts.")}`;
  const used = n.coverage.filter((c) => c.included).length;
  const sources = n.coverage
    .map(
      (c) =>
        `<li class="fnm-row"><span class="fnm-txmain"><strong>${esc(c.name)}</strong><span class="jds-hint">${esc(c.included ? `As of ${c.asOf ? shortDayLabel(c.asOf) : "now"}` : `Not included · ${String(c.reason ?? "").replace(/_/g, " ")}`)}</span></span><span class="fnm-money">${c.balanceCents === null ? "" : formatCents(c.balanceCents, iso)}</span></li>`
    )
    .join("");
  const start = r.historyPage * PAGE;
  const rows = [...n.points]
    .reverse()
    .slice(start, start + PAGE)
    .map(
      (p) =>
        `<li class="fnm-row"><span>${esc(shortDayLabel(p.date))}</span><span class="fnm-money">${formatCents(p.totalCents, iso)}</span></li>`
    )
    .join("");
  const pager = `<div class="fnm-chips">${r.historyPage > 0 ? button("Newer balances", { act: "rpt-hist-newer" }) : ""}${start + PAGE < n.points.length ? button("Older balances", { act: "rpt-hist-older" }) : ""}</div>`;
  return `${sectionHead("Net worth", `As of ${shortDayLabel(n.asOf)} · ${used} of ${n.coverage.length} accounts`)}<p class="fnm-report-figure">${formatCents(n.headlineCents, iso)}</p>${trend(n.points, `Net worth over ${n.points.length} days`, iso)}<div class="fnm-disclosures">${disclosure("sources", "Balance sources", r.open.sources, `<ul class="fnm-feed">${sources}</ul>`)}${disclosure("history", "Balance history", r.open.history, `<ul class="fnm-feed">${rows}</ul>${pager}`)}</div>`;
}

function bars(title, caption, list, iso, nameOf, group, month, folded, open) {
  if (list.length === 0) return "";
  const top = Math.max(...list.map(([, v]) => v));
  const items = list
    .map(
      ([k, v], i) =>
        `<li class="fnm-report-bar-row${i >= 5 ? " fnm-report-bar-row--fold" : ""}"><button type="button" class="jds-btn jds-btn--quiet jds-btn--sm" data-act="rpt-detail" data-group="${group}" data-key="${esc(k)}" data-month="${month}">${esc(nameOf(k))}</button><span class="fnm-money">${formatCents(v, iso)}</span><svg class="fnm-report-bar" height="6" aria-hidden="true"><rect width="${Math.max(2, Math.round((v / top) * 100))}%" height="6" rx="3" fill="var(--accent-fg)"/></svg></li>`
    )
    .join("");
  const more =
    folded > 5
      ? `<div class="fnm-report-more">${button(open ? "Show top 5" : `Show all ${folded}`, { act: "rpt-more", extra: ` data-id="${group}"` })}</div>`
      : "";
  return `<section><h3 class="fnm-subhead">${esc(title)}${caption ? `<span class="jds-rows__detail">${esc(caption)}</span>` : ""}</h3><ul class="fnm-report-bars${open ? " is-open" : ""}">${items}</ul>${more}</section>`;
}

function cashFlow(months, iso, r) {
  const peak = Math.max(
    1,
    ...months.map((m) => Math.max(m.cashFlow.incomeCents, m.cashFlow.outflowCents))
  );
  const w = 600;
  const h = 140;
  const slot = w / months.length;
  const y = (v) => h - 8 - (v / peak) * (h - 24);
  const cols = months
    .map((m, i) => {
      const x = i * slot + slot * 0.15;
      const bw = slot * 0.3;
      const inc = y(m.cashFlow.incomeCents);
      const out = y(m.cashFlow.outflowCents);
      const net = y(Math.max(0, m.cashFlow.netCents));
      return `<rect x="${x.toFixed(1)}" y="${inc.toFixed(1)}" width="${bw.toFixed(1)}" height="${(h - 8 - inc).toFixed(1)}" fill="var(--accent-fg)"/><rect x="${(x + bw + 2).toFixed(1)}" y="${out.toFixed(1)}" width="${bw.toFixed(1)}" height="${(h - 8 - out).toFixed(1)}" fill="var(--border-strong)"/><rect x="${x.toFixed(1)}" y="${(net - 1).toFixed(1)}" width="${(2 * bw + 2).toFixed(1)}" height="2" fill="var(--gold)"/>`;
    })
    .join("");
  const plot = chart(
    `<svg class="fnm-report-trend" viewBox="0 0 ${w} ${h}" preserveAspectRatio="none" role="img" aria-label="Income and outflow by month">${cols}</svg>`,
    formatCents(peak, iso),
    formatCents(0, iso),
    `<div class="fnm-report-months" style="grid-template-columns:repeat(${months.length},minmax(0,1fr))" aria-hidden="true">${months.map((m) => `<span>${esc(shortMonthLabel(m.month))}</span>`).join("")}</div>`
  );
  const table = `<table class="fnm-table"><thead><tr><th>Month</th><th>Income</th><th>Outflow</th><th>Net</th></tr></thead><tbody>${months.map((m) => `<tr><td>${esc(monthLabel(m.month))}</td><td><button type="button" class="jds-btn jds-btn--quiet jds-btn--sm" data-act="rpt-detail" data-group="income" data-key="" data-month="${m.month}">${formatCents(m.cashFlow.incomeCents, iso)}</button></td><td><button type="button" class="jds-btn jds-btn--quiet jds-btn--sm" data-act="rpt-detail" data-group="outflow" data-key="" data-month="${m.month}">${formatCents(m.cashFlow.outflowCents, iso)}</button></td><td>${formatCents(m.cashFlow.netCents, iso)}</td></tr>`).join("")}</tbody></table>`;
  return `<section>${sectionHead("Cash flow")}<div class="fnm-legend"><span>Income</span><span class="fnm-legend__out">Outflow</span><span class="fnm-legend__net">Net</span></div>${plot}<div class="fnm-disclosures">${disclosure("monthly", "Monthly numbers", r.open.monthly, table)}</div></section>`;
}

function detail(d, iso) {
  if (!d) return "";
  const body = d.error
    ? note("danger", "The transactions could not be loaded.")
    : !d.data
      ? loadingLine("Loading")
      : `<p class="fnm-money">Report amount ${formatCents(d.data.totalCents, iso)}</p><ul class="fnm-feed">${d.data.rows.map((t) => `<li class="fnm-row"><span class="fnm-txmain"><strong>${esc(t.name)}</strong><span class="jds-hint">${esc(`${shortDayLabel(t.date)} · ${t.accountName}${t.pending ? " · pending" : ""}`)}</span></span><span class="fnm-money">${formatCents(t.amountCents, iso)}</span></li>`).join("")}</ul><div class="fnm-chips">${d.offset > 0 ? button("Previous page", { act: "rpt-page-prev" }) : ""}${d.data.offset + d.data.rows.length < d.data.totalCount ? button("Next page", { act: "rpt-page-next" }) : ""}</div>`;
  return dialogHtml({
    title: d.title,
    body,
    footer: `${button("Reload details", { act: "rpt-detail-reload", variant: "quiet" })}${button("Close", { act: "dialog-close" })}`
  });
}

export function reportsView(r) {
  const controls = `<div class="jds-toolbar">${select(
    "months",
    PERIODS.map((m) => [m, `Last ${m} months`]),
    r.months,
    "Report period"
  )}${r.spend?.currencies?.length > 1 ? select("currency", [["", "Choose currency"], ...r.spend.currencies.map((c) => [c, c])], r.currency, "Choose currency") : ""}<span class="fnm-push">${button("Refresh", { act: "rpt-reload", variant: "quiet" })}</span></div>`;
  if (r.spendError && r.netError)
    return `${controls}${errorState("Spending could not be loaded", button("Try again", { act: "rpt-reload", size: "md" }))}`;
  if (!r.spend && !r.spendError) return `${controls}${loadingLine("Loading reports")}`;
  const s = r.spend;
  if (s && s.currencySelectionRequired)
    return `${controls}${emptyState("Choose a currency", "Your accounts use more than one currency.")}`;
  if (s && s.currencies.length === 0 && !r.net?.points?.length) {
    return `${controls}${emptyState("Nothing to report yet", "Add an account and Moss builds your reports.", button("Add an account", { act: "rpt-add-account", variant: "primary" }), true)}`;
  }
  const iso = s?.currency ?? r.currency ?? "USD";
  const months = s ? mergeSpending(s.window, s.own, s.shared) : [];
  const month = r.barMonth && s?.window.includes(r.barMonth) ? r.barMonth : defaultBarMonth(months);
  const picked = months.find((m) => m.month === month);
  const cats = new Map((s?.categories ?? []).map((c) => [c.id, c.name]));
  const catName = (id) => cats.get(id) ?? id;
  const spending = r.spendError
    ? errorState(
        "Spending could not be loaded",
        button("Try again", { act: "rpt-reload", size: "md" })
      )
    : !hasActivity(months)
      ? emptyState("No transactions yet", "Add or import transactions in Accounts.")
      : (() => {
          const monthSelect = select(
            "barMonth",
            (s.window ?? []).map((m) => [m, monthLabel(m)]),
            month,
            "Month for spending"
          );
          const c = ranked(picked?.byCategory ?? {});
          const p = ranked(picked?.byPayee ?? {}, 12);
          const body =
            c.length === 0
              ? emptyState("No spending this month")
              : `<div class="fnm-report-grid">${bars("By category", "", c, iso, catName, "category", month, c.length, r.open.category)}${bars("By payee", "Top 12", p, iso, (k) => k, "payee", month, p.length, r.open.payee)}</div>`;
          const shared = s.shared.length ? note("info", "Includes shared household accounts") : "";
          return `<section class="fnm-block fnm-block--tight"><div class="jds-section-head jds-section-head--center jds-section-head--rule"><h2 class="jds-section-head__title">Spending</h2><span class="fnm-push">${monthSelect}</span></div>${body}${shared}</section>${cashFlow(months, iso, r)}`;
        })();
  return `${controls}<div class="fnm-sections"><section>${netWorth(r, iso)}</section>${spending}</div>${detail(r.detail, iso)}`;
}

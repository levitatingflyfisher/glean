import { useEffect, useRef, useState } from 'react';
import type { Period } from '../types';
import { MONTH_ABBR, monthKey } from '../helpers';
import {
  PRESETS, monthPeriod, periodLabel, periodSpan, presetOf, presetPeriod, rangePeriod, yearPeriod,
  canStep, FIRST_YEAR, LAST_YEAR, type PeriodKind, type YM,
} from '../period';

/** Said at either end of the calendar, instead of stepping into a year the
 *  ledger cannot hold (the queries fell back to 1970). */
const RANGE_NOTE = `glean covers the years ${FIRST_YEAR}–${LAST_YEAR}`;

interface Props {
  period: Period;
  onChange: (next: Period) => void;
  onPrev: () => void;
  onNext: () => void;
  /** Today, for the presets (tests pin it). */
  today?: YM;
}

const UNIT: Record<PeriodKind, string> = { month: 'month', year: 'year', range: 'range' };
const KINDS: { kind: PeriodKind; label: string }[] = [
  { kind: 'month', label: 'Month' }, { kind: 'year', label: 'Year' }, { kind: 'range', label: 'Range' },
];

function nowYM(): YM {
  const d = new Date();
  return { year: d.getFullYear(), month: d.getMonth() + 1 };
}

/**
 * The one time control, in the app header: ‹ label ›. The arrows step by the
 * chosen unit; the label opens our own picker (never the native date input,
 * whose WebKitGTK popup only closes with Escape): a Month | Year | Range
 * switch, ‹ year › over a 12-month grid, and range presets. Clicking Month
 * or Year applies it at once and stays open to refine; it closes on Escape,
 * on a click outside, and after a choice in the grid.
 */
export default function PeriodPicker({ period, onChange, onPrev, onNext, today }: Props) {
  const [open, setOpen] = useState(false);
  const [kind, setKind] = useState<PeriodKind>(period.scope);
  const [viewYear, setViewYear] = useState(period.year);
  /** Range, custom: the first month picked, waiting for the last. */
  const [anchor, setAnchor] = useState<string | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const t = today ?? nowYM();

  function openPicker() {
    setKind(period.scope);
    setViewYear(period.scope === 'range' ? Number(periodSpan(period).to.slice(0, 4)) : period.year);
    setAnchor(null);
    setOpen(true);
  }

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.stopPropagation(); setOpen(false); } };
    const onDown = (e: MouseEvent) => {
      if (root.current && !root.current.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener('keydown', onKey);
    document.addEventListener('mousedown', onDown);
    return () => {
      document.removeEventListener('keydown', onKey);
      document.removeEventListener('mousedown', onDown);
    };
  }, [open]);

  function choose(p: Period) {
    onChange(p);
    setOpen(false);
  }

  /** The month a click on "Month" applies at once, in `viewYear`: the
   *  header's own month when it is in that year (a month, or a range's last
   *  month), else today's month in this year, else the year's last month
   *  for a year gone by and its first for one to come. */
  function monthFor(year: number): Period {
    const end = periodSpan(period).to;
    if (period.scope !== 'year' && Number(end.slice(0, 4)) === year) return monthPeriod(year, Number(end.slice(5, 7)));
    if (year === t.year) return monthPeriod(year, t.month);
    return monthPeriod(year, year < t.year ? 12 : 1);
  }

  /** A kind button applies at once (Month and Year; a range needs a choice)
   *  and leaves the picker open to refine — step the year, pick a month. */
  function pickKind(k: PeriodKind) {
    setKind(k);
    setAnchor(null);
    if (k === 'year') onChange(yearPeriod(viewYear));
    else if (k === 'month') onChange(monthFor(viewYear));
  }

  const span = periodSpan(period);
  const inPeriod = (key: string) => key >= span.from && key <= span.to;

  function pickMonth(m: number) {
    const key = monthKey(viewYear, m);
    if (kind === 'month') return choose(monthPeriod(viewYear, m));
    if (kind === 'year') return choose(yearPeriod(viewYear));
    if (anchor === null) { setAnchor(key); return; }
    choose(rangePeriod(anchor, key));
  }

  const preset = presetOf(period, t);
  const unit = UNIT[period.scope];

  return (
    <div className="period-nav" ref={root}>
      <button type="button" className="period-btn" onClick={onPrev} aria-label={`Previous ${unit}`}
              disabled={!canStep(period, -1)} title={canStep(period, -1) ? undefined : RANGE_NOTE}>‹</button>
      <button type="button" className="period-label" onClick={() => (open ? setOpen(false) : openPicker())}
              aria-haspopup="dialog" aria-expanded={open} title="Choose a month, a year or a range">
        {periodLabel(period)}
      </button>
      <button type="button" className="period-btn" onClick={onNext} aria-label={`Next ${unit}`}
              disabled={!canStep(period, 1)} title={canStep(period, 1) ? undefined : RANGE_NOTE}>›</button>

      {open && (
        <div className="period-pop" role="dialog" aria-label="Choose a period" data-testid="period-picker">
          <div className="seg" role="group" aria-label="Pick a">
            {KINDS.map(k => (
              <button key={k.kind} type="button" aria-pressed={kind === k.kind}
                      onClick={() => pickKind(k.kind)}>
                {k.label}
              </button>
            ))}
          </div>

          {kind === 'range' && (
            <div className="period-presets" role="group" aria-label="Ranges">
              {PRESETS.map(p => (
                <button key={p.id} type="button" className="period-preset" aria-pressed={preset === p.id}
                        onClick={() => choose(presetPeriod(p.id, t))}>
                  {p.label}
                </button>
              ))}
              <button type="button" className="period-preset" aria-pressed={period.scope === 'range' && preset === null}
                      onClick={() => setAnchor(null)}>
                Custom
              </button>
            </div>
          )}

          <div className="period-year">
            <button type="button" className="period-btn" aria-label="Previous year" disabled={viewYear <= FIRST_YEAR}
                    title={viewYear <= FIRST_YEAR ? RANGE_NOTE : undefined}
                    onClick={() => setViewYear(y => Math.max(FIRST_YEAR, y - 1))}>‹</button>
            {kind === 'year' ? (
              <button type="button" className="period-year-pick" onClick={() => choose(yearPeriod(viewYear))}
                      aria-pressed={period.scope === 'year' && period.year === viewYear}>
                {viewYear}
              </button>
            ) : (
              <span className="period-year-label">{viewYear}</span>
            )}
            <button type="button" className="period-btn" aria-label="Next year" disabled={viewYear >= LAST_YEAR}
                    title={viewYear >= LAST_YEAR ? RANGE_NOTE : undefined}
                    onClick={() => setViewYear(y => Math.min(LAST_YEAR, y + 1))}>›</button>
          </div>

          <div className="period-grid" role="group" aria-label={`Months of ${viewYear}`}>
            {MONTH_ABBR.map((name, i) => {
              const key = monthKey(viewYear, i + 1);
              const chosen = anchor !== null ? key === anchor : inPeriod(key);
              return (
                <button key={key} type="button" data-month={key} aria-pressed={chosen}
                        className={`period-month${key === monthKey(t.year, t.month) ? ' is-today' : ''}`}
                        onClick={() => pickMonth(i + 1)}>
                  {name}
                </button>
              );
            })}
          </div>

          <p className="t-caption period-hint">
            {kind === 'month' && 'Pick a month.'}
            {kind === 'year' && `Showing ${viewYear}. Step to another year and pick it.`}
            {kind === 'range' && (anchor
              ? `From ${MONTH_ABBR[Number(anchor.slice(5)) - 1]} ${anchor.slice(0, 4)}: now pick the last month.`
              : 'A preset, or pick the first month and then the last.')}
            {(viewYear <= FIRST_YEAR || viewYear >= LAST_YEAR) && ` ${RANGE_NOTE}.`}
          </p>
        </div>
      )}
    </div>
  );
}

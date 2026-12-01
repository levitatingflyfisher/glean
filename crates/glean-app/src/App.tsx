import { useState, useEffect, useCallback, useRef } from 'react';
import { onBackButtonPress } from '@tauri-apps/api/app';
import * as api from './api';
import { useJournalSetup, WhatGleanKeeps } from './components/JournalSetup';
import { MobileFolderChoice, explainStorageError } from './components/MobileFolderChoice';
import { usePeriod } from './hooks/usePeriod';
import { rangePeriod } from './period';
import PeriodPicker from './components/PeriodPicker';
import AddModal from './components/AddModal';
import { UndoProvider, UndoControls, UndoNotice } from './undo';
import Dashboard    from './screens/Dashboard';
import Transactions from './screens/Transactions';
import Accounts     from './screens/Accounts';
import Tithing      from './screens/Tithing';
import Budget       from './screens/Budget';
import Import       from './screens/Import';
import Transfers    from './screens/Transfers';
import Conflicts    from './screens/Conflicts';
import Rules        from './screens/Rules';
import Recurring    from './screens/Recurring';
import Reconcile    from './screens/Reconcile';
import Settings     from './screens/Settings';
import type { Basis, Period, ViewScope } from './types';
import BasisSwitch from './components/BasisSwitch';
import { FIXED, loadBasis, saveBasis, type BasisFixed } from './basis';
import { BUILT_IN, SHIPPED, customView, loadViewId, saveViewId, type ViewDef } from './views/catalog';
import { ViewTabs, ViewEditor } from './views/ViewTabs';
import type { ReviewStatus } from './reviewStatus';
import { useTextSizeHotkeys } from './hooks/useTextSize';

export type ScreenId =
  | 'dashboard' | 'transactions' | 'accounts'
  | 'tithing' | 'budget' | 'import'
  | 'transfers' | 'conflicts' | 'rules' | 'settings'
  | 'recurring' | 'reconcile';

/** Where a jump lands: a focus (a Dashboard section), a search seeded on
 *  Transactions, its review status, and the period the number behind the
 *  jump covers. */
export interface NavOpts { focus?: string; query?: string; period?: Period; status?: ReviewStatus }

export interface ScreenProps {
  period:    Period;
  reload:    () => void;
  reloadKey: number;
  isMobile:  boolean;
  /** Jump to another screen, optionally focusing a Dashboard section or
   *  seeding a filter (Transactions). `id` is a string so consumers need not
   *  import `ScreenId`. Optional so screens can be rendered standalone in tests
   *  and the drill-in degrades gracefully when absent. */
  navigate?: (id: string, opts?: NavOpts) => void;
  /** Set the one time control (e.g. "Show all its dates"). */
  onPeriod?: (next: Period) => void;
  /** The one shared filter (Dashboard and Transactions read it). */
  viewScope?: ViewScope | null;
  onViewScope?: (next: ViewScope | null) => void;
  /** The one reporting basis (the header's "Count spending" switch). */
  basis?: Basis;
}

/** How each screen relates to the basis switch: counted under it (absent),
 *  fixed with a reason (shown greyed), or counting nothing it changes
 *  (hidden). */
const SCREEN_BASIS: Partial<Record<ScreenId, BasisFixed | 'hidden'>> = {
  budget: FIXED.envelopes,
  transactions: FIXED.register,
  accounts: FIXED.balances,
  reconcile: FIXED.balances,
  tithing: FIXED.tithing,
  import: 'hidden', transfers: 'hidden', conflicts: 'hidden', rules: 'hidden',
  settings: 'hidden', recurring: 'hidden',
};

/** The screen a navigation id lands on. Insights is part of the Dashboard
 *  now, so an old "insights" link (and its focus) lands there; Review is a
 *  filter on Transactions, so an old "review" link lands there. */
export function resolveScreen(id: string): ScreenId {
  if (id === 'insights') return 'dashboard';
  if (id === 'review') return 'transactions';
  return id as ScreenId;
}

/** What a navigation carries: an old "review" link asks for Needs review. */
export function resolveNav(id: string, opts?: NavOpts): NavOpts | null {
  return id === 'review' ? { ...opts, status: 'needs' } : opts ?? null;
}

// Sidebar section definitions
const SIDEBAR_SECTIONS = [
  {
    label: null,
    items: [{ id: 'dashboard' as ScreenId, label: 'Dashboard', icon: '⊟' }],
  },
  {
    label: 'Money',
    items: [
      { id: 'transactions' as ScreenId, label: 'Transactions', icon: '↕' },
      { id: 'accounts'     as ScreenId, label: 'Accounts',     icon: '⊞' },
      { id: 'tithing'      as ScreenId, label: 'Tithing',      icon: '♦' },
      { id: 'budget'       as ScreenId, label: 'Budget',       icon: '◉' },
      { id: 'recurring'    as ScreenId, label: 'Recurring',    icon: '⟳' },
      { id: 'reconcile'    as ScreenId, label: 'Reconcile',    icon: '≡' },
    ],
  },
  {
    label: 'Actions',
    items: [
      { id: 'import' as ScreenId, label: 'Import', icon: '↓' },
    ],
  },
  {
    label: 'Manage',
    items: [
      { id: 'transfers' as ScreenId, label: 'Transfers', icon: '⇄' },
      { id: 'conflicts' as ScreenId, label: 'Conflicts', icon: '⚠' },
      { id: 'rules'     as ScreenId, label: 'Rules',     icon: '⊕' },
    ],
  },
];

// Bottom tab bar: 5 pinned + More
const BOTTOM_TABS = [
  { id: 'dashboard'    as ScreenId, label: 'Home',   icon: '⊟' },
  { id: 'transactions' as ScreenId, label: 'Txns',   icon: '↕' },
  { id: 'import'       as ScreenId, label: 'Import', icon: '↓' },
];

const MORE_SCREENS: { id: ScreenId; label: string }[] = [
  { id: 'accounts',   label: 'Accounts'   },
  { id: 'tithing',    label: 'Tithing'    },
  { id: 'budget',     label: 'Budget'     },
  { id: 'recurring',  label: 'Recurring'  },
  { id: 'reconcile',  label: 'Reconcile'  },
  { id: 'transfers',  label: 'Transfers'  },
  { id: 'conflicts',  label: 'Conflicts'  },
  { id: 'rules',      label: 'Rules'      },
  { id: 'settings',   label: 'Settings'   },
];

export default function App() {
  useTextSizeHotkeys();
  const [journalDir, setJournalDir]     = useState<string | null>(null);
  const [initialized, setInitialized]   = useState(false);
  const [initError, setInitError]       = useState<string | null>(null);
  const [isMobile, setIsMobile]         = useState(false);
  // Phone: asking where the journal should live (no desktop folder picker there).
  const [choosing, setChoosing]         = useState(false);
  const [activeScreen, setActiveScreen] = useState<ScreenId>('dashboard');
  const [showAdd, setShowAdd]           = useState(false);
  const [showMore, setShowMore]         = useState(false);
  const [reloadKey, setReloadKey]       = useState(0);
  const [pendingNav, setPendingNav]     = useState<NavOpts | null>(null);
  // One filter for every screen that filters: narrow it on the Dashboard
  // and Transactions shows the same rows, and back again.
  const [viewScope, setViewScope]       = useState<ViewScope | null>(null);
  // One basis for every card on every view; remembered on this device.
  const [basis, setBasisState]          = useState<Basis>(loadBasis);
  const setBasis = (b: Basis) => { setBasisState(b); saveBasis(b); };
  // The Dashboard's view: glean's own, a familiar layout or the household's
  // own (glean.toml); the last one used is remembered on this device.
  const [viewId, setViewIdState]        = useState<string>(loadViewId);
  const setViewId = (id: string) => { setViewIdState(id); saveViewId(id); };
  const [customViews, setCustomViews]   = useState<ViewDef[]>([]);
  const [editor, setEditor]             = useState<{ editing: ViewDef | null } | null>(null);

  const { period, setPeriod, prev, next } = usePeriod();
  // Pending transactions across every date: the "Needs review" badge, and
  // the span of their dates — where a Needs review link sets the header.
  const [pending, setPending]           = useState<api.UnreviewedSummary | null>(null);
  const unreviewed = pending?.count ?? null;

  useEffect(() => {
    async function init() {
      let p = 'linux';
      try { p = api.getPlatform(); } catch {}
      const mobile = p === 'android' || p === 'ios';
      mobileRef.current = mobile;
      setIsMobile(mobile);

      await startUp();
    }
    init();
  }, []);

  // Hardware back (Android): dismiss the open overlay, else step back to the
  // dashboard. The listener is registered ONLY while something is dismissible;
  // on the dashboard with nothing open it is unregistered, so the system
  // default (background the app) applies — no back-button trap.
  useEffect(() => {
    if (!isMobile) return;
    const dismissible = showAdd || showMore || activeScreen !== 'dashboard';
    if (!dismissible) return;
    let unregister: (() => void) | undefined;
    let cancelled = false;
    onBackButtonPress(() => {
      if (showAdd) setShowAdd(false);
      else if (showMore) setShowMore(false);
      else setActiveScreen('dashboard');
    })
      .then((l) => {
        if (cancelled) l.unregister();
        else unregister = () => l.unregister();
      })
      .catch(() => {}); // desktop / older runtimes: no back-button plugin
    return () => {
      cancelled = true;
      unregister?.();
    };
  }, [isMobile, showAdd, showMore, activeScreen]);

  function opened(dir: string) {
    setInitError(null);
    setJournalDir(dir);
    setInitialized(true);
  }

  // Read through a ref: `init` sets the platform and calls `startUp` in the
  // same tick, before a re-render could hand it the new `isMobile`.
  const mobileRef = useRef(false);
  function describeError(err: unknown, dir: string) {
    return mobileRef.current ? explainStorageError(err, dir) : String(err);
  }

  // Pick a folder, then open it or offer to set a new journal up there. On a
  // phone, "Choose a different folder" reopens the phone's folder choice.
  const setup = useJournalSetup(opened, () => { setInitError(null); setChoosing(true); }, describeError);

  /** Open the journal glean already knows. The native side knows the folder
   *  (the one chosen last time; on a phone, else a journal already inside
   *  glean's private folder, where every earlier version kept it); the page
   *  never names it. With none, the desktop shows its folder step and a phone
   *  asks where to keep it (`MobileFolderChoice`). Every failure lands in
   *  `initError`, shown with "Try again" and "Choose where to keep it": never
   *  an endless "Setting up..." (A4), never the desktop picker (N-4). */
  async function startUp() {
    setInitError(null);
    setChoosing(false);
    try {
      const dir = await api.openSavedStore();
      if (dir) opened(dir);
      else if (mobileRef.current) setChoosing(true);
    } catch (err) {
      if (!mobileRef.current) { setInitError(String(err)); return; }
      const explained = explainStorageError(err, null);
      setInitError(explained !== String(err)
        ? explained
        : `Could not open glean's journal on this device: ${String(err)}`);
    }
  }

  /** The phone's folder choice: the same folder step as desktop. */
  function chooseMobileDir(picked: api.PickedDir) {
    setChoosing(false);
    setup.consider(picked);
  }

  const reload = useCallback(() => setReloadKey(k => k + 1), []);

  useEffect(() => {
    if (!initialized) return;
    let cancelled = false;
    Promise.resolve()
      .then(() => api.getViews())
      .then(vs => { if (!cancelled) setCustomViews((vs ?? []).map(customView)); })
      .catch(() => { if (!cancelled) setCustomViews([]); });
    return () => { cancelled = true; };
  }, [initialized, reloadKey]);

  useEffect(() => {
    if (!initialized) return;
    let cancelled = false;
    Promise.resolve(api.unreviewedSummary())
      .then(p => { if (!cancelled) setPending(p && typeof p.count === 'number' ? p : null); })
      .catch(() => { if (!cancelled) setPending(null); });
    return () => { cancelled = true; };
  }, [initialized, reloadKey]);

  function navigate(id: string, rawOpts?: NavOpts) {
    // A Needs review link (the sidebar's, the Dashboard's, an old "review")
    // that names no period lands on the span of every pending row, so the
    // list it opens holds the count the badge showed.
    let opts = resolveNav(id, rawOpts) ?? undefined;
    if (opts?.status === 'needs' && !opts.period && pending?.first && pending.last) {
      opts = { ...opts, period: rangePeriod(pending.first.slice(0, 7), pending.last.slice(0, 7)) };
    }
    // A jump carries its time range in the one time control, so the header
    // says what the destination shows.
    if (opts?.period) setPeriod(opts.period);
    // Insights is part of the Dashboard now: an old link (and its focus)
    // lands on the Dashboard section it meant.
    setActiveScreen(resolveScreen(id));
    setShowMore(false);
    // Plain navigations clear any pending focus/query; a targeted navigation
    // (e.g. a Dashboard tile click) carries it to the destination screen.
    // An old "review" link asks for Transactions on Needs review.
    setPendingNav(opts ?? null);
  }

  /** "Needs review" is a link to Transactions with the status set — not a screen. */
  const needsReview = () => navigate('transactions', { status: 'needs' });
  const badge = unreviewed !== null && unreviewed > 0 && (
    <span className="nav-badge" aria-label={`${unreviewed} to review`}>{unreviewed}</span>
  );

  if (!initialized) {
    return (
      <div className="setup-screen">
        <h1>glean</h1>
        {isMobile ? (
          choosing ? (
            <MobileFolderChoice onChoose={chooseMobileDir} />
          ) : initError ? (
            <>
              <div className="error" role="alert" style={{ maxWidth: 440 }}>{initError}</div>
              {setup.view}
              <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', justifyContent: 'center' }}>
                <button className="btn-primary" onClick={startUp}>Try again</button>
                <button className="btn-secondary" onClick={() => { setInitError(null); setChoosing(true); }}>
                  Choose where to keep it
                </button>
              </div>
            </>
          ) : setup.offering || setup.error ? (
            <>
              {setup.view}
              {setup.error && (
                <button className="btn-secondary" onClick={() => { setup.setError(null); setChoosing(true); }}>
                  Choose where to keep it
                </button>
              )}
            </>
          ) : (
            <p>Setting up your journal…</p>
          )
        ) : (
          <>
            <WhatGleanKeeps />
            {initError && <div className="error" role="alert" style={{ maxWidth: 440 }}>{initError}</div>}
            {setup.view}
            <button className="btn-primary" onClick={setup.pick}>
              Choose a folder…
            </button>
          </>
        )}
      </div>
    );
  }

  const screenProps: ScreenProps = {
    period, reload, reloadKey, isMobile, navigate, viewScope, onViewScope: setViewScope, onPeriod: setPeriod, basis,
  };
  const allViews: ViewDef[] = [...SHIPPED, ...customViews];
  // A remembered view that has since been removed falls back to the Dashboard.
  const activeView = allViews.find(v => v.id === viewId) ?? BUILT_IN[0];
  const screenBasis = activeScreen === 'dashboard' ? activeView.fixed : SCREEN_BASIS[activeScreen];
  async function deleteView(v: ViewDef) {
    try {
      await api.deleteView(v.name);
      setViewId('dashboard');
      reload();
    } catch { /* it stays; nothing changed */ }
  }

  function renderScreen() {
    switch (activeScreen) {
      case 'dashboard':    return (
        <Dashboard {...screenProps} focus={pendingNav?.focus} view={activeView}
                   onEditView={activeView.group === 'custom' ? () => setEditor({ editing: activeView }) : undefined}
                   onDeleteView={activeView.group === 'custom' ? () => void deleteView(activeView) : undefined} />
      );
      case 'transactions': return <Transactions {...screenProps} initialQuery={pendingNav?.query} nav={pendingNav} />;
      case 'accounts':     return <Accounts     {...screenProps} />;
      case 'tithing':      return <Tithing      {...screenProps} />;
      case 'budget':       return <Budget       {...screenProps} />;
      case 'import':       return <Import       {...screenProps} />;
      case 'transfers':    return <Transfers    {...screenProps} />;
      case 'conflicts':    return <Conflicts    {...screenProps} />;
      case 'rules':        return <Rules        {...screenProps} />;
      case 'recurring':    return <Recurring    {...screenProps} />;
      case 'reconcile':    return <Reconcile    {...screenProps} />;
      case 'settings':     return <Settings     {...screenProps} />;
    }
  }

  return (
    <UndoProvider reloadKey={reloadKey} onChanged={reload}>
    <div className="app">
      {/* Desktop sidebar */}
      <aside className="app-sidebar">
        <div className="sidebar-logo" title={journalDir ?? undefined}>glean</div>

        {SIDEBAR_SECTIONS.map((section, si) => (
          <div key={si}>
            {section.label && (
              <div className="sidebar-section-label">{section.label}</div>
            )}
            {section.label === 'Actions' && (
              <button className="sidebar-nav-item" onClick={needsReview}
                      title="Transactions that need review, on the Transactions list">
                <span>✓</span>
                <span>Needs review</span>
                {badge}
              </button>
            )}
            {section.items.map(item => (
              <button
                key={item.id}
                className={`sidebar-nav-item${activeScreen === item.id ? ' active' : ''}`}
                onClick={() => navigate(item.id)}
              >
                <span>{item.icon}</span>
                <span>{item.label}</span>
              </button>
            ))}
          </div>
        ))}

        <div className="sidebar-footer">
          <button
            className={`sidebar-nav-item${activeScreen === 'settings' ? ' active' : ''}`}
            onClick={() => navigate('settings')}
          >
            <span>⚙</span>
            <span>Settings</span>
          </button>
        </div>
      </aside>

      {/* Main content column */}
      <div className="app-main">
        <header className="app-header">
          <span className="logo">glean</span>
          <PeriodPicker period={period} onChange={setPeriod} onPrev={prev} onNext={next} />
          <UndoControls />
          <span className="spacer" />
          {screenBasis !== 'hidden' && (
            <BasisSwitch basis={basis} onChange={setBasis} fixed={screenBasis ?? null} />
          )}
          <button className="add-btn" title="Add transaction" onClick={() => setShowAdd(true)}>+</button>
        </header>
        <UndoNotice />
        {activeScreen === 'dashboard' && (
          <ViewTabs views={allViews} active={activeView.id} onPick={setViewId} onNew={() => setEditor({ editing: null })} />
        )}

        <main className="app-content">
          {renderScreen()}
        </main>
      </div>

      {/* Mobile bottom tab bar */}
      <nav className="app-bottom-nav">
        {BOTTOM_TABS.map(tab => (
          <button
            key={tab.id}
            className={`bottom-nav-item${activeScreen === tab.id ? ' active' : ''}`}
            onClick={() => navigate(tab.id)}
          >
            <span className="bottom-nav-icon">{tab.icon}</span>
            <span>{tab.label}</span>
          </button>
        ))}
        <button className="bottom-nav-item" onClick={needsReview}>
          <span className="bottom-nav-icon">✓</span>
          <span>Review{badge ? ' ' : ''}{badge}</span>
        </button>
        <button
          className={`bottom-nav-item${showMore ? ' active' : ''}`}
          onClick={() => setShowMore(v => !v)}
        >
          <span className="bottom-nav-icon">⋯</span>
          <span>More</span>
        </button>
      </nav>

      {/* Mobile More sheet */}
      {showMore && (
        <div className="more-sheet">
          {MORE_SCREENS.map(s => (
            <button
              key={s.id}
              className={`more-sheet-item${activeScreen === s.id ? ' active' : ''}`}
              onClick={() => navigate(s.id)}
            >
              {s.label}
            </button>
          ))}
        </div>
      )}

      {editor && (
        <ViewEditor editing={editor.editing} onClose={() => setEditor(null)}
                    onSaved={(name) => { setEditor(null); setViewId(`custom:${name}`); reload(); }} />
      )}

      {showAdd && (
        <AddModal
          period={period}
          onClose={() => setShowAdd(false)}
          onSaved={() => { setShowAdd(false); reload(); }}
        />
      )}
    </div>
    </UndoProvider>
  );
}

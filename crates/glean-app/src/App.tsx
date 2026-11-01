import { useState, useEffect, useCallback } from 'react';
import { onBackButtonPress } from '@tauri-apps/api/app';
import * as api from './api';
import { usePeriod } from './hooks/usePeriod';
import PeriodNav from './components/PeriodNav';
import AddModal from './components/AddModal';
import Dashboard    from './screens/Dashboard';
import Transactions from './screens/Transactions';
import Review       from './screens/Review';
import Accounts     from './screens/Accounts';
import Tithing      from './screens/Tithing';
import Budget       from './screens/Budget';
import Insights     from './screens/Insights';
import Import       from './screens/Import';
import Transfers    from './screens/Transfers';
import Conflicts    from './screens/Conflicts';
import Rules        from './screens/Rules';
import Recurring    from './screens/Recurring';
import Reconcile    from './screens/Reconcile';
import Settings     from './screens/Settings';
import type { Period } from './types';

export type ScreenId =
  | 'dashboard' | 'transactions' | 'review' | 'accounts'
  | 'tithing' | 'budget' | 'insights' | 'import'
  | 'transfers' | 'conflicts' | 'rules' | 'settings'
  | 'recurring' | 'reconcile';

export interface ScreenProps {
  period:    Period;
  reload:    () => void;
  reloadKey: number;
  isMobile:  boolean;
  /** Jump to another screen, optionally focusing a metric (Insights) or
   *  seeding a filter (Transactions). `id` is a string so consumers need not
   *  import `ScreenId`. Optional so screens can be rendered standalone in tests
   *  and the drill-in degrades gracefully when absent. */
  navigate?: (id: string, opts?: { focus?: string; query?: string }) => void;
}

// Sidebar section definitions
const SIDEBAR_SECTIONS = [
  {
    label: null,
    items: [{ id: 'dashboard' as ScreenId, label: 'Dashboard', icon: '⊟' }],
  },
  {
    label: 'MONEY',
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
    label: 'ACTIONS',
    items: [
      { id: 'review' as ScreenId, label: 'Review', icon: '✓' },
      { id: 'import' as ScreenId, label: 'Import', icon: '↓' },
    ],
  },
  {
    label: 'INSIGHTS',
    items: [
      { id: 'insights' as ScreenId, label: 'Insights', icon: '▲' },
    ],
  },
  {
    label: 'MANAGE',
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
  { id: 'review'       as ScreenId, label: 'Review', icon: '✓' },
  { id: 'import'       as ScreenId, label: 'Import', icon: '↓' },
];

const MORE_SCREENS: { id: ScreenId; label: string }[] = [
  { id: 'accounts',   label: 'Accounts'   },
  { id: 'tithing',    label: 'Tithing'    },
  { id: 'budget',     label: 'Budget'     },
  { id: 'recurring',  label: 'Recurring'  },
  { id: 'reconcile',  label: 'Reconcile'  },
  { id: 'insights',   label: 'Insights'   },
  { id: 'transfers',  label: 'Transfers'  },
  { id: 'conflicts',  label: 'Conflicts'  },
  { id: 'rules',      label: 'Rules'      },
  { id: 'settings',   label: 'Settings'   },
];

export default function App() {
  const [journalDir, setJournalDir]     = useState<string | null>(null);
  const [initialized, setInitialized]   = useState(false);
  const [initError, setInitError]       = useState<string | null>(null);
  const [isMobile, setIsMobile]         = useState(false);
  const [activeScreen, setActiveScreen] = useState<ScreenId>('dashboard');
  const [showAdd, setShowAdd]           = useState(false);
  const [showMore, setShowMore]         = useState(false);
  const [reloadKey, setReloadKey]       = useState(0);
  const [pendingNav, setPendingNav]     = useState<{ focus?: string; query?: string } | null>(null);

  const { period, prev, next, toggleScope } = usePeriod();

  useEffect(() => {
    async function init() {
      let p = 'linux';
      try { p = api.getPlatform(); } catch {}
      const mobile = p === 'android' || p === 'ios';
      setIsMobile(mobile);

      // The native side knows the folder (the fixed app folder on a phone,
      // the last-picked one on the desktop); the page never names it.
      try {
        opened(await api.openSavedStore());
      } catch (err) {
        setInitError(String(err));
      }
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

  function opened(dir: string | null) {
    if (!dir) return;
    setJournalDir(dir);
    setInitialized(true);
  }

  async function handlePickDir() {
    setInitError(null);
    try {
      opened(await api.initStore());
    } catch (err) {
      setInitError(String(err));
    }
  }

  const reload = useCallback(() => setReloadKey(k => k + 1), []);

  function navigate(id: string, opts?: { focus?: string; query?: string }) {
    setActiveScreen(id as ScreenId);
    setShowMore(false);
    // Plain navigations clear any pending focus/query; a targeted navigation
    // (e.g. a Dashboard tile click) carries it to the destination screen.
    setPendingNav(opts ?? null);
  }

  if (!initialized) {
    return (
      <div className="setup-screen">
        <h1>glean</h1>
        {isMobile ? (
          <p>Setting up your journal…</p>
        ) : (
          <>
            <p>Select your journal directory to get started.</p>
            {initError && <div className="error">{initError}</div>}
            <button className="btn-primary" onClick={handlePickDir}>
              Choose Journal Directory
            </button>
          </>
        )}
      </div>
    );
  }

  const screenProps: ScreenProps = { period, reload, reloadKey, isMobile, navigate };

  function renderScreen() {
    switch (activeScreen) {
      case 'dashboard':    return <Dashboard    {...screenProps} />;
      case 'transactions': return <Transactions {...screenProps} initialQuery={pendingNav?.query} />;
      case 'review':       return <Review       {...screenProps} />;
      case 'accounts':     return <Accounts     {...screenProps} />;
      case 'tithing':      return <Tithing      {...screenProps} />;
      case 'budget':       return <Budget       {...screenProps} />;
      case 'insights':     return <Insights     {...screenProps} focus={pendingNav?.focus} />;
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
    <div className="app">
      {/* Desktop sidebar */}
      <aside className="app-sidebar">
        <div className="sidebar-logo" title={journalDir ?? undefined}>glean</div>

        {SIDEBAR_SECTIONS.map((section, si) => (
          <div key={si}>
            {section.label && (
              <div className="sidebar-section-label">{section.label}</div>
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
          <PeriodNav period={period} onPrev={prev} onNext={next} onToggle={toggleScope} />
          <span className="spacer" />
          <button className="add-btn" title="Add transaction" onClick={() => setShowAdd(true)}>+</button>
        </header>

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

      {showAdd && (
        <AddModal
          period={period}
          onClose={() => setShowAdd(false)}
          onSaved={() => { setShowAdd(false); reload(); }}
        />
      )}
    </div>
  );
}

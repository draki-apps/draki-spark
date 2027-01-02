import {
  ChevronLeft,
  ChevronRight,
  Maximize2,
  Monitor,
  Moon,
  Sun,
} from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import {
  NATIVE_SCREENSHOTS,
  NATIVE_SHOWCASE_COPY,
} from '../../data/screenshots';
import {
  NATIVE_SCREENSHOTS_ZH,
  NATIVE_SHOWCASE_COPY_ZH,
} from '../../data/screenshots-zh';
import { withRuntimeBase } from '../../lib/urls';
import { NativeScreenshotLightbox } from './NativeScreenshotLightbox';
import { NativeShowcaseInspector } from './NativeShowcaseInspector';

interface NativeDesktopShowcaseProps {
  baseUrl: string;
  locale?: 'en' | 'zh';
  webPreviewHref?: string;
}

export default function NativeDesktopShowcase({
  baseUrl,
  locale = 'en',
  webPreviewHref,
}: NativeDesktopShowcaseProps) {
  const zh = locale === 'zh';
  const items = zh ? NATIVE_SCREENSHOTS_ZH : NATIVE_SCREENSHOTS;
  const copy = zh ? NATIVE_SHOWCASE_COPY_ZH : NATIVE_SHOWCASE_COPY;

  const [activeIndex, setActiveIndex] = useState(0);
  const [shotTheme, setShotTheme] = useState<'light' | 'dark'>('dark');
  const [lightboxOpen, setLightboxOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  // Sync with page theme on mount and whenever #sp-theme-toggle mutates html[data-theme]
  useEffect(() => {
    const readDocTheme = (): 'light' | 'dark' =>
      document.documentElement.dataset.theme === 'light' ? 'light' : 'dark';

    setShotTheme(readDocTheme());

    const observer = new MutationObserver(() => {
      setShotTheme(readDocTheme());
    });
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-theme'],
    });
    return () => observer.disconnect();
  }, []);

  // Preload all WebP captures for instant zero-flicker theme and tab switching
  useEffect(() => {
    for (const entry of items) {
      if (entry.light) {
        const imgLight = new Image();
        imgLight.src = withRuntimeBase(baseUrl, entry.light.webp);
      }
      const imgDark = new Image();
      imgDark.src = withRuntimeBase(baseUrl, entry.dark.webp);
    }
  }, [baseUrl, items]);

  // Keyboard navigation: Esc closes lightbox; ArrowLeft / ArrowRight cycles views
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.tagName === 'SELECT' ||
          target.isContentEditable)
      ) {
        return;
      }

      if (lightboxOpen) {
        if (e.key === 'Escape') {
          e.preventDefault();
          setLightboxOpen(false);
        } else if (e.key === 'ArrowLeft') {
          e.preventDefault();
          setActiveIndex(prev => (prev - 1 + items.length) % items.length);
        } else if (e.key === 'ArrowRight') {
          e.preventDefault();
          setActiveIndex(prev => (prev + 1) % items.length);
        }
        return;
      }

      const root = rootRef.current;
      if (!root) return;
      const rect = root.getBoundingClientRect();
      const vh = window.innerHeight || 900;
      const isVisible = rect.bottom > 80 && rect.top < vh - 80;
      const hasFocusInside = root.contains(document.activeElement);

      if (!isVisible && !hasFocusInside) return;

      if (e.key === 'ArrowLeft') {
        e.preventDefault();
        setActiveIndex(prev => (prev - 1 + items.length) % items.length);
      } else if (e.key === 'ArrowRight') {
        e.preventDefault();
        setActiveIndex(prev => (prev + 1) % items.length);
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [items.length, lightboxOpen]);

  const current = items[activeIndex] ?? items[0];
  const effectiveTheme: 'light' | 'dark' =
    shotTheme === 'light' && current.light ? 'light' : 'dark';
  const activeAsset =
    effectiveTheme === 'light' && current.light ? current.light : current.dark;
  const activeAlt =
    effectiveTheme === 'light' && current.altLight
      ? current.altLight
      : current.altDark;
  const activeFilename =
    activeAsset.webp.split('/').pop()?.replace('.webp', '') ?? current.id;

  const stepPrev = () =>
    setActiveIndex(prev => (prev - 1 + items.length) % items.length);
  const stepNext = () => setActiveIndex(prev => (prev + 1) % items.length);

  const stageBackground =
    effectiveTheme === 'light'
      ? 'radial-gradient(60% 55% at 50% 35%, rgba(43, 140, 255, 0.12), transparent 72%), linear-gradient(135deg, #e3e9f4 0%, #eff3fb 50%, #dce5f3 100%)'
      : 'radial-gradient(62% 58% at 50% 42%, rgba(43, 140, 255, 0.18), transparent 72%), radial-gradient(38% 40% at 80% 76%, rgba(16, 185, 129, 0.1), transparent 70%), #090b11';

  return (
    <div
      ref={rootRef}
      data-testid="native-desktop-showcase"
      className="not-content sp-surface overflow-hidden rounded-2xl"
    >
      {/* Top Studio Chrome Bar */}
      <div className="sp-card-header flex flex-wrap items-center justify-between gap-2.5 px-3.5 py-3 sm:px-5">
        <div className="flex flex-wrap items-center gap-2.5">
          <div
            className="hidden items-center gap-1.5 sm:flex"
            aria-hidden="true"
          >
            <span className="h-2.5 w-2.5 rounded-full bg-[#ff5f57]/85" />
            <span className="h-2.5 w-2.5 rounded-full bg-[#febc2e]/85" />
            <span className="h-2.5 w-2.5 rounded-full bg-[#28c840]/85" />
          </div>

          <span className="sp-eyebrow-emerald inline-flex items-center gap-1.5 rounded-full border border-[#10b981]/35 bg-[#10b981]/12 px-2.5 py-0.5 font-mono text-[11px] font-semibold">
            <Monitor className="h-3 w-3 shrink-0" />
            {copy.nativeBadge}
          </span>

          <span className="sp-dim hidden font-mono text-[11px] lg:inline">
            {copy.toolbarMeta}
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <fieldset
            className="sp-inset m-0 inline-flex min-w-0 items-center rounded-xl p-0.5"
            aria-label={copy.themeGroupLabel}
          >
            <button
              type="button"
              data-testid="native-theme-light"
              aria-pressed={shotTheme === 'light'}
              onClick={() => setShotTheme('light')}
              className={`inline-flex cursor-pointer items-center gap-1 rounded-lg px-2.5 py-1 font-mono text-[11px] font-medium transition-colors ${
                shotTheme === 'light'
                  ? 'bg-[#1a73e8] text-white'
                  : 'sp-secondary hover:opacity-100'
              }`}
            >
              <Sun className="h-3 w-3" />
              <span>{copy.lightLabel}</span>
            </button>
            <button
              type="button"
              data-testid="native-theme-dark"
              aria-pressed={shotTheme === 'dark'}
              onClick={() => setShotTheme('dark')}
              className={`inline-flex cursor-pointer items-center gap-1 rounded-lg px-2.5 py-1 font-mono text-[11px] font-medium transition-colors ${
                shotTheme === 'dark'
                  ? 'bg-[#1a73e8] text-white'
                  : 'sp-secondary hover:opacity-100'
              }`}
            >
              <Moon className="h-3 w-3" />
              <span>{copy.darkLabel}</span>
            </button>
          </fieldset>

          <button
            type="button"
            data-testid="native-shot-zoom"
            onClick={() => setLightboxOpen(true)}
            className="sp-inset sp-secondary inline-flex cursor-pointer items-center gap-1.5 rounded-xl px-2.5 py-1.5 font-mono text-[11px] font-medium transition-colors hover:border-[#1a73e8]/50"
          >
            <Maximize2 className="h-3 w-3" />
            <span>{copy.zoomLabel}</span>
          </button>

          {webPreviewHref && (
            <a
              href={webPreviewHref}
              className="sp-eyebrow-blue hidden items-center gap-1 rounded-xl border border-[#2b8cff]/35 bg-[#2b8cff]/10 px-2.5 py-1.5 font-mono text-[11px] font-medium no-underline transition-colors hover:bg-[#2b8cff]/18 sm:inline-flex"
            >
              {copy.jumpToWebLabel}
            </a>
          )}
        </div>
      </div>

      {/* Feature Tab Strip */}
      <div className="sp-divider border-b px-3.5 py-2.5 sm:px-5">
        <div
          className="flex items-center gap-1.5 overflow-x-auto pb-0.5"
          role="tablist"
          aria-label={copy.nativeBadge}
        >
          {items.map((item, idx) => {
            const active = idx === activeIndex;
            return (
              <button
                key={item.id}
                id={`sp-native-tab-${item.id}`}
                data-testid={`native-tab-${item.id}`}
                type="button"
                role="tab"
                aria-selected={active}
                aria-controls="sp-native-tabpanel"
                onClick={() => setActiveIndex(idx)}
                className={`inline-flex shrink-0 cursor-pointer items-center gap-1.5 rounded-xl border px-3 py-1.5 text-xs font-medium transition-colors ${
                  active
                    ? 'border-[#1a73e8] bg-[#1a73e8] text-white shadow-sm'
                    : 'sp-inset sp-secondary hover:border-[#1a73e8]/45'
                }`}
              >
                <span>{item.tabLabel}</span>
                {item.light && (
                  <span
                    title={copy.dualThemeTag}
                    className={`inline-flex items-center gap-0.5 rounded-full px-1.5 py-0.5 font-mono text-[9.5px] ${
                      active
                        ? 'bg-white/20 text-white'
                        : 'sp-code-chip border-0 py-0 text-[9.5px]'
                    }`}
                  >
                    ☀/☾
                  </span>
                )}
              </button>
            );
          })}
        </div>
      </div>

      {/* Main Split Stage */}
      <div
        id="sp-native-tabpanel"
        role="tabpanel"
        aria-labelledby={`sp-native-tab-${current.id}`}
        className="grid items-stretch lg:grid-cols-[minmax(0,740px)_1fr]"
      >
        <div
          className="relative flex flex-col items-center justify-center p-3.5 sm:p-6"
          style={{ background: stageBackground }}
        >
          <button
            type="button"
            onClick={() => setLightboxOpen(true)}
            aria-label={`${copy.zoomLabel}: ${current.headline}`}
            data-testid="native-stage-image-btn"
            className="group relative block w-full max-w-[720px] cursor-zoom-in overflow-hidden rounded-[16px] border border-black/12 shadow-[0_26px_70px_-20px_rgba(15,23,42,0.45)] focus-visible:outline-2 focus-visible:outline-[#1a73e8] dark:border-white/14"
          >
            <picture key={activeAsset.webp}>
              <source
                srcSet={withRuntimeBase(baseUrl, activeAsset.webp)}
                type="image/webp"
              />
              <img
                data-testid="native-active-img"
                src={withRuntimeBase(baseUrl, activeAsset.png)}
                alt={activeAlt}
                width={activeAsset.width}
                height={activeAsset.height}
                loading="eager"
                decoding="sync"
                className="block h-auto w-full object-contain transition-transform duration-300 group-hover:scale-[1.008]"
              />
            </picture>
          </button>

          <div className="mt-3.5 flex w-full max-w-[720px] items-center justify-between gap-2">
            <span
              className={`truncate rounded-lg border px-2.5 py-1 font-mono text-[11px] ${
                effectiveTheme === 'light'
                  ? 'border-slate-900/12 bg-white/85 text-slate-700'
                  : 'border-white/10 bg-white/[0.06] text-[#b9c2d6]'
              }`}
            >
              {activeFilename} · {activeAsset.width}×{activeAsset.height}
            </span>

            <div className="flex items-center gap-1.5">
              <button
                type="button"
                data-testid="native-prev-btn"
                onClick={stepPrev}
                aria-label={copy.prevLabel}
                className={`inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-lg border transition-colors ${
                  effectiveTheme === 'light'
                    ? 'border-slate-900/15 bg-white/90 text-slate-800 hover:bg-white'
                    : 'border-white/14 bg-white/[0.07] text-white hover:bg-white/[0.15]'
                }`}
              >
                <ChevronLeft className="h-4 w-4" />
              </button>
              <button
                type="button"
                data-testid="native-next-btn"
                onClick={stepNext}
                aria-label={copy.nextLabel}
                className={`inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-lg border transition-colors ${
                  effectiveTheme === 'light'
                    ? 'border-slate-900/15 bg-white/90 text-slate-800 hover:bg-white'
                    : 'border-white/14 bg-white/[0.07] text-white hover:bg-white/[0.15]'
                }`}
              >
                <ChevronRight className="h-4 w-4" />
              </button>
            </div>
          </div>
        </div>

        <NativeShowcaseInspector
          items={items}
          activeIndex={activeIndex}
          shotTheme={shotTheme}
          copy={copy}
          onSelectIndex={setActiveIndex}
        />
      </div>

      <NativeScreenshotLightbox
        open={lightboxOpen}
        baseUrl={baseUrl}
        items={items}
        activeIndex={activeIndex}
        shotTheme={shotTheme}
        copy={copy}
        onClose={() => setLightboxOpen(false)}
        onSelectIndex={setActiveIndex}
        onChangeTheme={setShotTheme}
      />
    </div>
  );
}

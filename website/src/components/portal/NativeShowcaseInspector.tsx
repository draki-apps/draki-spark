import { Keyboard } from 'lucide-react';
import type {
  NativeScreenshotItem,
  NativeShowcaseCopy,
} from '../../data/screenshots';

interface NativeShowcaseInspectorProps {
  items: NativeScreenshotItem[];
  activeIndex: number;
  shotTheme: 'light' | 'dark';
  copy: NativeShowcaseCopy;
  onSelectIndex: (idx: number) => void;
}

export function NativeShowcaseInspector({
  items,
  activeIndex,
  shotTheme,
  copy,
  onSelectIndex,
}: NativeShowcaseInspectorProps) {
  const current = items[activeIndex] ?? items[0];
  const hasDualTheme = Boolean(current.light);

  return (
    <div className="sp-divider flex flex-col justify-between gap-5 border-t p-4 sm:p-6 lg:border-t-0 lg:border-l">
      <div className="space-y-3.5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="sp-eyebrow-blue font-mono text-[11px] font-semibold tracking-[0.06em]">
            {String(activeIndex + 1).padStart(2, '0')} /{' '}
            {String(items.length).padStart(2, '0')} · {current.badge}
          </span>
          <span className="sp-inset sp-secondary rounded-md px-2 py-0.5 font-mono text-[10.5px]">
            {hasDualTheme ? copy.dualThemeTag : copy.darkOnlyTag}
          </span>
        </div>

        <h3 className="sp-heading text-lg leading-snug font-semibold tracking-[-0.02em] sm:text-[1.2rem]">
          {current.headline}
        </h3>

        <p className="sp-muted text-[0.88rem] leading-[1.7]">
          {current.caption}
        </p>

        {shotTheme === 'light' && !hasDualTheme && (
          <div className="sp-inset rounded-xl px-3 py-2.5 text-xs leading-relaxed">
            <p className="sp-secondary m-0">{copy.darkOnlyNotice}</p>
            <div className="mt-2 flex flex-wrap gap-1.5">
              {[0, 1].map(i => (
                <button
                  key={items[i].id}
                  type="button"
                  onClick={() => onSelectIndex(i)}
                  className="sp-eyebrow-blue cursor-pointer rounded-md border border-[#1a73e8]/35 bg-[#1a73e8]/12 px-2 py-0.5 font-mono text-[11px] font-medium"
                >
                  {items[i].shortLabel} →
                </button>
              ))}
            </div>
          </div>
        )}

        <div className="flex flex-wrap items-center gap-1.5 pt-1">
          {current.chips.map(chip => (
            <span
              key={chip}
              className="sp-inset sp-secondary rounded-md px-2.5 py-1 font-mono text-[11px] font-medium"
            >
              {chip}
            </span>
          ))}
        </div>
      </div>

      <div className="sp-divider space-y-3 border-t pt-3.5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="sp-secondary font-mono text-xs font-medium">
            {current.shortcutHint}
          </span>
          <span className="sp-dim font-mono text-[10.5px]">
            {copy.captureCountLabel}
          </span>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-1.5">
            {items.map((item, idx) => (
              <button
                key={item.id}
                type="button"
                aria-label={item.tabLabel}
                onClick={() => onSelectIndex(idx)}
                className={`h-2 cursor-pointer rounded-full transition-all ${
                  idx === activeIndex
                    ? 'w-6 bg-[#1a73e8]'
                    : 'w-2 bg-slate-400/40 hover:bg-slate-400/70'
                }`}
              />
            ))}
          </div>
          <span className="sp-dim inline-flex items-center gap-1 font-mono text-[10.5px]">
            <Keyboard className="h-3 w-3" />
            {copy.keyboardHint}
          </span>
        </div>
      </div>
    </div>
  );
}

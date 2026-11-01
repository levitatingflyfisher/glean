import { periodLabel } from '../api';
import type { Period } from '../types';

interface Props {
  period:   Period;
  onPrev:   () => void;
  onNext:   () => void;
  onToggle: () => void;
}

export default function PeriodNav({ period, onPrev, onNext, onToggle }: Props) {
  return (
    <div className="period-nav">
      <button className="period-btn" onClick={onPrev}>‹</button>
      <button className="period-label" onClick={onToggle} title="Toggle month/year">
        {periodLabel(period)}
      </button>
      <button className="period-btn" onClick={onNext}>›</button>
    </div>
  );
}

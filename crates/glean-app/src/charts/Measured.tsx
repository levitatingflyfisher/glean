import type { ReactNode } from 'react';
import { useCardWidth } from './useCardWidth';

/**
 * A block that measures its own width (design D10) and hands it to a chart:
 * `<Measured>{(w) => <BarSeries width={w} … />}</Measured>`. The chart itself
 * still takes a plain number and never touches the DOM.
 */
export default function Measured({ children, className }: {
  children: (width: number) => ReactNode;
  className?: string;
}) {
  const [ref, width] = useCardWidth<HTMLDivElement>();
  return <div ref={ref} className={className} style={{ width: '100%', minWidth: 0 }}>{children(width)}</div>;
}

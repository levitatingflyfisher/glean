import { describe, it, expect } from 'vitest';
import { categoryName } from '../categoryName';

describe('categoryName — the one display name for a category', () => {
  it('title-cases the leaf of the account path', () => {
    expect(categoryName('expenses:housing')).toBe('Housing');
    expect(categoryName('expenses:food:groceries')).toBe('Groceries');
    expect(categoryName('expenses:eating-out')).toBe('Eating out');
    expect(categoryName('expenses:kids_school')).toBe('Kids school');
  });
  it('keeps acronyms and the folded tail readable', () => {
    expect(categoryName('expenses:food:CSA')).toBe('CSA');
    expect(categoryName('Other')).toBe('Everything else');
    expect(categoryName('Kept')).toBe('Kept');
  });
  it('prefers a user-defined label when one is given', () => {
    expect(categoryName('expenses:food', new Map([['expenses:food', 'Food & groceries']]))).toBe('Food & groceries');
  });
});

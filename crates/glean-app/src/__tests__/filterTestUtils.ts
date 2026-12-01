import { fireEvent, screen } from '@testing-library/react';

/** Open "+ Add filter" and choose a kind of condition. */
export async function openFilter(kind: 'Category' | 'Account' | 'Tag' | 'Payee'): Promise<void> {
  fireEvent.click(await screen.findByRole('button', { name: '+ Add filter' }));
  fireEvent.click(screen.getByRole('menuitem', { name: kind }));
}

/** Add a tag condition through the filter bar's tag picker. */
export async function addTagFilter(tag: string): Promise<void> {
  await openFilter('Tag');
  fireEvent.click(await screen.findByRole('button', { name: tag }));
  fireEvent.click(screen.getByRole('button', { name: 'Done' }));
}

/** Tick trees in a Category or Account picker, then Done. */
export async function addTreeFilter(kind: 'Category' | 'Account', paths: string[]): Promise<void> {
  await openFilter(kind);
  const picker = await screen.findByTestId('filter-picker');
  for (const p of paths) {
    const box = picker.querySelector(`label[title="${p}"] input`) as HTMLInputElement;
    fireEvent.click(box);
  }
  fireEvent.click(screen.getByRole('button', { name: 'Done' }));
}

/** Set the payee condition. */
export async function addPayeeFilter(text: string): Promise<void> {
  await openFilter('Payee');
  fireEvent.change(await screen.findByLabelText(/payee contains/i), { target: { value: text } });
  fireEvent.click(screen.getByRole('button', { name: 'Done' }));
}

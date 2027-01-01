// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { Guard } from '../../desktop/src/Guard';

afterEach(cleanup);

it('keeps a fault in its part, and lets the user try again', () => {
  vi.spyOn(console, 'error').mockImplementation(() => undefined);
  // jsdom tells of each fault itself, too.
  window.addEventListener('error', (event) => event.preventDefault());
  let isBroken = true;
  const Part = () => {
    if (isBroken) throw new Error('No luck.');
    return <p>All is well</p>;
  };
  const { rerender } = render(<Guard name="This folder" of="a" children={<Part />} />);
  expect(screen.getByRole('alert').textContent).toContain('This folder stopped working');
  isBroken = false;
  fireEvent.click(screen.getByText('Try again'));
  expect(screen.getByText('All is well')).toBeTruthy();
  isBroken = true;
  rerender(<Guard name="This folder" of="a" children={<Part />} />);
  expect(screen.getByRole('alert')).toBeTruthy();
  // Another folder begins anew by itself.
  isBroken = false;
  rerender(<Guard name="This folder" of="b" children={<Part />} />);
  expect(screen.getByText('All is well')).toBeTruthy();
});

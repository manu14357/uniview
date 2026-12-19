import { useId, type FormEvent } from 'react';

interface PasswordFormProps {
  /** Such as "This presentation is password protected". */
  title: string;
  /** The last password did not open the file. */
  wrong: boolean;
  onSubmit: (password: string) => void;
}

/** Asks for the password of a file. Only the worker sees it; it is not kept anywhere. */
export function PasswordForm({ title, wrong, onSubmit }: PasswordFormProps) {
  const id = useId();
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const value = new FormData(event.currentTarget).get('password');
    if (typeof value === 'string') onSubmit(value);
  };
  return (
    <div className="uv-panel">
      <form className="uv-password" onSubmit={submit}>
        <label className="uv-panel-title" htmlFor={id}>
          {title}
        </label>
        {wrong && (
          <div className="uv-error-text" id={`${id}-wrong`} role="alert">
            That password is not correct. Try again.
          </div>
        )}
        <input
          id={id}
          name="password"
          type="password"
          autoComplete="off"
          autoFocus
          required
          placeholder="Password"
          aria-invalid={wrong}
          aria-describedby={wrong ? `${id}-wrong` : undefined}
        />
        <button type="submit" className="uv-button">
          Open
        </button>
      </form>
    </div>
  );
}

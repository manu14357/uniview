import { Component, type ReactNode } from 'react';

interface GuardProps {
  /** What is inside, as it is called in the message. */
  name: string;
  /** Another value begins anew, such as another folder. */
  of?: string | null;
  children: ReactNode;
}

/** Keeps a fault in one part from taking the whole window with it. */
export class Guard extends Component<GuardProps, { problem: string | null }> {
  override state = { problem: null };
  static getDerivedStateFromError = (cause: unknown) => ({ problem: cause instanceof Error ? cause.message : String(cause) });

  override componentDidUpdate(before: GuardProps) {
    if (this.state.problem !== null && before.of !== this.props.of) this.setState({ problem: null });
  }

  override render() {
    if (this.state.problem === null) return this.props.children;
    return (
      <div className="nothing guard" role="alert">
        <strong>{this.props.name} stopped working</strong>
        <span>Your files are not touched by this. {this.state.problem}</span>
        <button type="button" className="button" onClick={() => this.setState({ problem: null })}>
          Try again
        </button>
      </div>
    );
  }
}

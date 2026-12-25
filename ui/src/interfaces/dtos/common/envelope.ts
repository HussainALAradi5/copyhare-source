/** The one event envelope the core sends. */
export interface Envelope<T> {
  type: string;
  at: string;
  data: T;
}

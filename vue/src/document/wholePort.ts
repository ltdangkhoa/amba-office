/**
 * `port` whose host gets whole texts only. Half an emoji in a comment, a reply or a slide's notes makes
 * a host that reads the JSON of a call strictly refuse all of it, and every retry. Text that has none is
 * passed on as it is, and so are bytes. Everything else is the port's own. `wholeCalls` is the renderer's:
 * this folder also serves a host without it.
 */
export function withWholeCalls<P extends { host(): object | null }>(port: P, wholeCalls: <T extends object>(calls: T) => T): P {
  let last: object | null = null;
  let calls: object | null = null;
  const host = () => {
    const now = port.host();
    if (now !== last) [last, calls] = [now, now && wholeCalls(now)];
    return calls;
  };
  return Object.create(port, { host: { value: host, enumerable: true } }) as P;
}

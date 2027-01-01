import net from "node:net";

/** Stops when something already listens on a port: a server left from another run would answer for this one's. */
export async function needFreePorts(...ports) {
  for (const port of ports) {
    const busy = await new Promise((done) => {
      const s = net.connect({ port, host: "127.0.0.1" });
      s.once("connect", () => (s.destroy(), done(true)));
      s.once("error", () => done(false));
    });
    if (busy) {
      console.error(`Port ${port} is in use, perhaps by a server left from an earlier run. Stop it first.`);
      process.exit(1);
    }
  }
}

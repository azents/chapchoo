export interface FixturePorts {
  general: number;
  admin: number;
  generalWeb: number;
  adminWeb: number;
  redis: number;
}

// The OS can offer a just-released port again. Include the broker in the
// same allocation as both HTTP and RPC pairs, including during cutover.
export async function fixturePorts(
  candidate: () => Promise<number>,
): Promise<FixturePorts> {
  const ports = new Set<number>();
  for (let count = 0; count < 32 && ports.size < 5; count += 1) {
    ports.add(await candidate());
  }
  const [general, admin, generalWeb, adminWeb, redis] = ports;
  if (!general || !admin || !generalWeb || !adminWeb || !redis) {
    throw new Error("Could not allocate five distinct fixture ports");
  }
  return { general, admin, generalWeb, adminWeb, redis };
}

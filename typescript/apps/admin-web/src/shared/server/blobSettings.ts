import { invalidResponse } from "@chapchoo/web-core/errors";
import { z } from "zod";

const wireFields = {
  endpoint: 1,
  region: 2,
  bucket: 3,
  prefix: 4,
  accessKeyId: 5,
  secretAccessKey: 6,
  sessionToken: 7,
  admission: 8,
} as const;

const field = z.enum(Object.keys(wireFields) as (keyof typeof wireFields)[]);
const edit = z.discriminatedUnion("action", [
  z.strictObject({
    field,
    action: z.literal("set"),
    value: z.string().min(1).max(8192),
  }),
  z.strictObject({ field, action: z.literal("clear") }),
]);

export const blobUpdate = z.strictObject({
  expectedRevision: z.bigint().nonnegative(),
  edits: z
    .array(edit)
    .min(1)
    .max(8)
    .refine(
      (edits) => new Set(edits.map(({ field }) => field)).size === edits.length,
    ),
});

export function blobPatch(input: z.infer<typeof blobUpdate>) {
  return {
    expectedRevision: input.expectedRevision,
    edits: input.edits.map((edit) => ({
      field: wireFields[edit.field],
      ...(edit.action === "set" ? { set: edit.value } : { clear: {} }),
    })),
  };
}

type WireView = {
  revision: bigint;
  locationBound?: boolean;
  fields: Array<{
    field: number;
    source: number;
    writable: boolean;
    configured: boolean;
    environmentVariable?: string;
    savedAtMs?: bigint;
    value?: string;
  }>;
  invalidField?: number;
};

export function blobView(view: WireView) {
  const names = Object.entries(wireFields) as [
    keyof typeof wireFields,
    number,
  ][];
  if (view.revision < 0n || view.fields.length !== names.length) {
    return invalidResponse();
  }
  return {
    revision: view.revision,
    locationBound: view.locationBound,
    fields: names.map(([name, id]) => {
      const item = view.fields.find((entry) => entry.field === id);
      if (!item || ![0, 1, 2, 3].includes(item.source)) {
        return invalidResponse();
      }
      const secret = id === 5 || id === 6 || id === 7;
      return {
        name,
        secret,
        ownershipUnknown: item.source === 0,
        writable: item.writable && (item.source === 1 || item.source === 2),
        configured: item.source !== 0 && item.configured,
        environmentVariable:
          item.source === 3 ? item.environmentVariable : void 0,
        saved: item.savedAtMs !== void 0,
        invalid: view.invalidField === id,
        value: secret || item.source === 0 ? void 0 : item.value,
      };
    }),
  };
}

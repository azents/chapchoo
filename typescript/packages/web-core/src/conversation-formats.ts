import addFormats from "ajv-formats";
import type { Format, FormatDefinition } from "ajv";
import type { FormatName } from "ajv-formats";

function isStringDefinition(
  definition: Format,
): definition is FormatDefinition<string> {
  return (
    typeof definition === "object" &&
    "validate" in definition &&
    !definition.async &&
    definition.type !== "number"
  );
}

function formatCheck(name: FormatName): (value: string) => boolean {
  const definition = addFormats.default.get(name, "full");
  const validate = isStringDefinition(definition)
    ? definition.validate
    : definition;
  if (validate instanceof RegExp) {
    return (value) => validate.test(value);
  }
  if (typeof validate === "function") {
    return validate;
  }
  throw new Error(`Expected a synchronous string validator for ${name}`);
}

// Reuse the full format rules without compiling a schema in the WebView.
const formats = new Map([
  ["email", formatCheck("email")],
  ["uri", formatCheck("uri")],
  ["date", formatCheck("date")],
  ["date-time", formatCheck("date-time")],
]);
/** Only producer-defined known formats constrain input; unknown formats are annotations. */
export function validConversationFormat(
  format: string | undefined,
  value: string,
): boolean {
  const check = format === undefined ? undefined : formats.get(format);
  return check === undefined || check(value);
}

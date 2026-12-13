#!/usr/bin/env bash
# Only a freshly created simulator trusts this disposable loopback CA.
set -euo pipefail
cd "$(dirname "$0")/../../.."
source swift/toolchain.sh
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
root=$(mktemp -d)
simulator=''
peer=''
cleanup() {
  if [[ -n "$peer" ]]; then
    touch "$root/finish"
    kill "$peer" 2>/dev/null || true
    wait "$peer" 2>/dev/null || true
  fi
  if [[ -n "$simulator" ]]; then
    xcrun simctl shutdown "$simulator" >/dev/null 2>&1 || true
    xcrun simctl delete "$simulator"
  fi
  rm -rf "$root"
}
trap cleanup EXIT
bash swift/scripts/ios.sh generate
simulator=$(xcrun simctl create Chapchoo-Relay "$IOS_SIMULATOR_MODEL" "$IOS_RUNTIME")
xcrun simctl bootstatus "$simulator" -b
(
  cd "$root"
  umask 077
  printf '%s\n' '[req]' 'distinguished_name=subject' 'x509_extensions=ca' '[subject]' '[ca]' 'basicConstraints=critical,CA:TRUE' > ca.cnf
  openssl req -config ca.cnf -x509 -newkey rsa:2048 -nodes -days 1 -sha256 -subj /CN=Chapchoo-Disposable \
    -keyout ca.key -out ca.pem
  openssl req -new -newkey rsa:2048 -nodes -subj /CN=localhost -keyout leaf.key -out leaf.csr
  printf '%s\n' 'subjectAltName=IP:127.0.0.1' 'extendedKeyUsage=serverAuth' 'basicConstraints=CA:FALSE' > extensions
  openssl x509 -req -sha256 -days 1 -in leaf.csr -CA ca.pem -CAkey ca.key \
    -CAcreateserial -extfile extensions -out leaf.pem
  openssl x509 -in ca.pem -outform der -out ca.cer
)
xcrun simctl keychain "$simulator" add-root-cert "$root/ca.cer"
(cd rust/apps/desktop && cargo test --locked simulator_relay_peer --no-run)
derived="${RELAY_DERIVED_DATA:-$root/DerivedData}"
xcodebuild build-for-testing -project swift/apps/chapchoo-ios/Chapchoo.xcodeproj -scheme Chapchoo \
  -disableAutomaticPackageResolution -clonedSourcePackagesDirPath "$PWD/swift/.tools/app-packages" \
  -configuration Release -destination "platform=iOS Simulator,id=$simulator" \
  -derivedDataPath "$derived" ENABLE_TESTABILITY=YES CODE_SIGNING_ALLOWED=YES CODE_SIGN_IDENTITY=-
export CHAPCHOO_RELAY_TEST_DIR="$root"
(cd rust/apps/desktop && exec cargo test --locked simulator_relay_peer -- --ignored --nocapture) &
peer=$!
for _ in {1..300}; do
  [[ -s "$root/scan" ]] && break
  kill -0 "$peer"
  sleep 0.1
done
test -s "$root/scan"
python3 - "$derived/Build/Products" "$root" <<'PY'
import pathlib, plistlib, sys
products, scratch = map(pathlib.Path, sys.argv[1:])
source, = products.glob("Chapchoo_*.xctestrun")
data = plistlib.loads(source.read_bytes())
def replace(value):
    if isinstance(value, str):
        return value.replace("__TESTROOT__", str(products))
    if isinstance(value, dict):
        return {k:replace(v) for k,v in value.items()}
    if isinstance(value, list):
        return [replace(v) for v in value]
    return value
data = replace(data)
target = data["ChapchooTests"]
target["EnvironmentVariables"]["CHAPCHOO_RELAY_TEST_CODE"] = (scratch / "scan").read_text()
(scratch / "relay.xctestrun").write_bytes(plistlib.dumps(data))
PY
xcodebuild test-without-building -xctestrun "$root/relay.xctestrun" \
  -destination "platform=iOS Simulator,id=$simulator" -parallel-testing-enabled NO \
  -only-testing:ChapchooTests -resultBundlePath "$root/result.xcresult" > "$root/test.log" 2>&1 || {
    grep -E 'error:|failed|issue|recorded' "$root/test.log" |cut -c1-200 || true
    exit 1
  }
grep -q "Disposable comparison $(cat "$root/digits")" "$root/test.log"
touch "$root/finish"
wait "$peer"
peer=''
printf '%s\n' 'Paired Mac, matching comparison, both Agents and account data verified.'

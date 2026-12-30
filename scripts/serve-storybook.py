"""Serve a static Storybook build for local browser tests."""

import argparse
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer


class StorybookHandler(SimpleHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_request(self, code="-", size="-"):
        # Keep failures visible without streaming one CI line per successful asset.
        if not isinstance(code, int) or code >= 400:
            super().log_request(code, size)


class StorybookServer(ThreadingHTTPServer):
    # Browsers load Storybook's module and stylesheet dependencies in bursts.
    request_queue_size = 128


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("port", type=int)
    parser.add_argument("directory")
    args = parser.parse_args()

    handler = partial(StorybookHandler, directory=args.directory)
    with StorybookServer(("127.0.0.1", args.port), handler) as server:
        server.serve_forever()


if __name__ == "__main__":
    main()

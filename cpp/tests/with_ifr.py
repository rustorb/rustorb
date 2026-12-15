"""Runs a test command with the rustorb-ifr daemon serving
crates/rustorb-ifr/tests/data on a free loopback port, whose corbaloc: URL
is in RUSTORB_TEST_IFR (the Interface Repository tests of the C++
bindings, test_ifr and test_classic_ifr).

    python with_ifr.py RUSTORB_IFR_BINARY DATA_DIR COMMAND...
"""

import os
import socket
import subprocess
import sys
import time


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def main(argv):
    if len(argv) < 4:
        print(__doc__, file=sys.stderr)
        return 2
    binary, data, command = argv[1], argv[2], argv[3:]
    port = free_port()
    daemon = subprocess.Popen(
        [binary, "-start", str(port), "-load-dir", data,
         "-ORBendPoint", "giop:tcp:127.0.0.1:%d" % port, "-ignoreport"],
        stdout=subprocess.DEVNULL,
    )
    try:
        for _ in range(400):
            if daemon.poll() is not None:
                print("rustorb-ifr exited with %d" % daemon.returncode, file=sys.stderr)
                return 1
            try:
                socket.create_connection(("127.0.0.1", port), 0.1).close()
                break
            except OSError:
                time.sleep(0.05)
        else:
            print("rustorb-ifr did not start", file=sys.stderr)
            return 1
        env = dict(os.environ, RUSTORB_TEST_IFR="corbaloc::127.0.0.1:%d/InterfaceRepository" % port)
        return subprocess.call(command, env=env)
    finally:
        daemon.terminate()
        daemon.wait()


if __name__ == "__main__":
    sys.exit(main(sys.argv))

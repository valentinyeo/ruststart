#!/usr/bin/env python3
import subprocess
import sys


def main():
    mut = subprocess.run(
        ["cargo", "test", "--test", "formal_invariants", "--features", "break-invariant"],
        capture_output=True,
        text=True,
    )
    if mut.returncode == 0:
        print("MUTATION PROOF FAILED: formal_invariants passed with break-invariant enabled!", file=sys.stderr)
        sys.exit(1)

    real = subprocess.run(
        ["cargo", "test", "--test", "formal_invariants"],
        capture_output=True,
        text=True,
    )
    if real.returncode != 0:
        print(real.stdout)
        print(real.stderr, file=sys.stderr)
        sys.exit(real.returncode)

    print("MUTATION PROOF PASSED: break-invariant caught and real build passed.")


if __name__ == "__main__":
    main()

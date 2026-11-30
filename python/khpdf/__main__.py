"""The `khpdf` command (also `python -m khpdf`): same tool as the Rust binary."""

import sys

from ._khpdf import run_cli


def main() -> None:
    sys.exit(run_cli(["khpdf", *sys.argv[1:]]))


if __name__ == "__main__":
    main()

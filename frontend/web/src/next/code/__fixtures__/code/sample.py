# Reads a file's lines.
import sys


def lines(path: str) -> list[str]:
    with open(path) as f:
        return f.read().splitlines()


if __name__ == "__main__":
    print(len(lines(sys.argv[1])), True)

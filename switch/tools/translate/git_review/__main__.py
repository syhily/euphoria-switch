import sys
from pathlib import Path

if __spec__ and __spec__.parent:
    from .cli import main
else:
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from git_review.cli import main

if __name__ == "__main__":
    raise SystemExit(main())

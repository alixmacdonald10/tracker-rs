# /// script
# requires-python = ">=3.12,<3.15"
# dependencies = [
#     "astropy==8.0.3",
#     "matplotlib==3.11.1",
#     "numpy==2.5.5",
#     "scikit-image==0.26.0",
#     "scipy==1.18.0",
#     "sgp4==2.25",
# ]
# ///
"""Writes the streak ends that the Python prototype measures, for the local streak test.

Usage: uv run --locked --script tools/streak_reference.py <prototype.py> <image folder> <output folder>

The image folder holds one group in each subfolder. The prototype finds each streak by its own
method, with no model. The output comes from the real images, so it must stay outside this
repository.
"""

import importlib.util
import json
import sys
from pathlib import Path

from astropy.io import fits

REPOSITORY = Path(__file__).resolve().parents[1]
FITS_SUFFIXES = {".fit", ".fits", ".fts"}


def load(prototype: Path):
    """The prototype as a module, loaded from its own file."""
    spec = importlib.util.spec_from_file_location("prototype", prototype)
    if spec is None or spec.loader is None:
        sys.exit("The prototype is not a Python file.")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def ends_of(module, group: Path) -> dict:
    """The start and end pixel of the streak in each image of one group."""
    files = [p for p in group.iterdir() if p.suffix.lower() in FITS_SUFFIXES]
    files.sort(key=lambda path: fits.getheader(path)["DATE-OBS"])
    measured = module.measure(files)
    if measured is None:
        sys.exit("The prototype found no streak in one of the groups.")
    pixels = measured[-1]
    return {
        f"{group.name}/{path.name}": [[float(v) for v in end] for end in ends]
        for path, ends in zip(files, pixels, strict=True)
    }


def main(arguments: list[str]) -> str:
    """Writes the answers for every group and returns a summary."""
    try:
        prototype, images, output = (Path(argument).resolve() for argument in arguments)
    except ValueError:
        sys.exit(__doc__)
    if output.is_relative_to(REPOSITORY):
        sys.exit("The output must be outside the repository.")
    groups = sorted(path for path in images.iterdir() if path.is_dir())
    if not groups:
        sys.exit("The image folder has no subfolders.")

    module = load(prototype)
    answers = {}
    for group in groups:
        answers |= ends_of(module, group)
    output.mkdir(parents=True, exist_ok=True)
    (output / "streaks.json").write_text(json.dumps(answers, indent=1))
    return f"wrote the answers for {len(answers)} images in {len(groups)} groups"


if __name__ == "__main__":
    sys.stdout.write(main(sys.argv[1:]) + "\n")

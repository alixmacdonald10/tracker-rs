# /// script
# requires-python = ">=3.12"
# dependencies = ["astropy==8.0.3", "numpy==2.5.5"]
# ///
"""Writes the answers from astropy that the local image test compares with.

Usage: uv run --locked --script tools/reference.py <image folder> <output folder>

The output comes from the real images, so it must stay outside this repository.
"""

import json
import sys
import warnings
from pathlib import Path

import numpy as np
from astropy.io import fits
from astropy.time import Time
from astropy.wcs import WCS, FITSFixedWarning

REPOSITORY = Path(__file__).resolve().parents[1]
FITS_SUFFIXES = {".fit", ".fits", ".fts"}
# Two telescope programs name the site cards differently.
SITE_CARDS = (("OBSLAT", "OBSLON", "OBSALT"), ("SITELAT", "STELONG", "ELEVATIO"))


def describe(path: Path) -> dict:
    """Returns the answers for one image."""
    header, data = fits.getheader(path), fits.getdata(path)
    cards = SITE_CARDS[0] if "OBSLAT" in header else SITE_CARDS[1]
    latitude, longitude, altitude = (float(header[card]) for card in cards)
    values = data.astype(np.uint64).ravel()
    order = np.arange(1, values.size + 1, dtype=np.uint64)
    height, width = data.shape
    columns, rows = np.linspace(0, width - 1, 5), np.linspace(0, height - 1, 5)
    grid = [(float(x), float(y)) for y in rows for x in columns]
    ra, dec = WCS(header).all_pix2world(*zip(*grid, strict=True), 0)
    return {
        "width": width,
        "height": height,
        "pixel_sum": int(values.sum()),
        # This sum changes when two pixels swap places.
        "pixel_ordered_sum": int((values * order).sum()),
        "latitude_deg": latitude,
        "longitude_deg": (longitude + 180) % 360 - 180,
        "altitude_m": altitude,
        "start_unix_s": float(Time(header["DATE-OBS"], scale="utc").unix),
        "exposure_s": float(header["EXPTIME"]),
        "sky": [
            [x, y, float(a), float(d)]
            for (x, y), a, d in zip(grid, ra, dec, strict=True)
        ],
    }


def main(arguments: list[str]) -> str:
    """Writes the answers for every image and returns a summary."""
    try:
        images, output = (Path(argument).resolve() for argument in arguments)
    except ValueError:
        sys.exit(__doc__)
    if output.is_relative_to(REPOSITORY):
        sys.exit("The output must be outside the repository.")
    paths = sorted(p for p in images.rglob("*") if p.suffix.lower() in FITS_SUFFIXES)
    if not paths:
        sys.exit("The image folder has no FITS files.")

    warnings.simplefilter("ignore", FITSFixedWarning)
    answers = {path.relative_to(images).as_posix(): describe(path) for path in paths}
    output.mkdir(parents=True, exist_ok=True)
    (output / "images.json").write_text(json.dumps(answers, indent=1))
    return f"wrote the answers for {len(answers)} images"


if __name__ == "__main__":
    sys.stdout.write(main(sys.argv[1:]) + "\n")

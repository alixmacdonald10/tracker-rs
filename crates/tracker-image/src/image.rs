use std::{
    fmt::Debug,
    fs::File,
    io::{BufRead, BufReader, Seek},
    ops::RangeInclusive,
    panic::{self, AssertUnwindSafe},
    path::Path,
};

use fitsrs::{Fits, HDU, Pixels, card::Value};
use satkit::Instant;

use crate::{
    ImageError, Wcs,
    header::{self, FitsHeader},
};

/// Large enough for a 61 megapixel camera. It limits the memory that a bad header can claim.
const MAX_SIDE: usize = 16_384;
const MAX_EXPOSURE_S: f64 = 86_400.0;
/// FITS stores an unsigned 16-bit pixel as a signed value, moved down by this offset.
const UNSIGNED_OFFSET: f64 = 32_768.0;

/// Where the telescope stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Site {
    pub latitude_deg: f64,
    /// East of Greenwich, from -180 to 180.
    pub longitude_deg: f64,
    pub altitude_m: f64,
}

impl Site {
    fn from_header(header: &FitsHeader) -> Result<Self, ImageError> {
        // Two telescope programs name these cards differently.
        let [latitude, longitude, altitude] = if header.get("OBSLAT").is_some() {
            ["OBSLAT", "OBSLON", "OBSALT"]
        } else {
            ["SITELAT", "STELONG", "ELEVATIO"]
        };
        let latitude_deg = number_in(header, latitude, -90.0..=90.0)?;
        let east = number_in(header, longitude, -360.0..=360.0)?;
        Ok(Self {
            latitude_deg,
            longitude_deg: (east + 180.0).rem_euclid(360.0) - 180.0,
            altitude_m: number_in(header, altitude, -500.0..=10_000.0)?,
        })
    }
}

/// One FITS file from a telescope.
#[derive(Debug)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    /// Row by row, in file order.
    pub pixels: Vec<u16>,
    pub site: Site,
    /// The start of the exposure (UTC).
    pub start: Instant,
    pub exposure_s: f64,
    pub wcs: Wcs,
}

impl Image {
    /// Reads the image in the file at `path`.
    ///
    /// # Errors
    /// Returns an [`ImageError`] when the file cannot be opened or is not a supported image.
    pub fn open(path: &Path) -> Result<Self, ImageError> {
        Self::read(BufReader::new(File::open(path)?))
    }

    /// Reads an image from `reader`.
    ///
    /// # Errors
    /// Returns an [`ImageError`] when the data is not a supported image.
    pub fn read(reader: impl BufRead + Seek + Debug) -> Result<Self, ImageError> {
        let mut file = Fits::from_reader(reader);
        // The FITS library panics on some damaged headers, such as one with a lone quote.
        // The reader is not used again after a panic.
        let first = panic::catch_unwind(AssertUnwindSafe(|| file.next()))
            .map_err(|_| ImageError::NotFits(None))?;
        let hdu = match first {
            Some(Ok(HDU::Primary(hdu))) => hdu,
            Some(Err(cause)) => return Err(ImageError::NotFits(Some(cause))),
            _ => return Err(ImageError::NotFits(None)),
        };
        let header = hdu.get_header();

        // Check the whole header before the pixels take memory.
        let (width, height) = dimensions(header)?;
        let wcs = Wcs::from_header(header)?;
        let site = Site::from_header(header)?;
        let start = Instant::from_rfc3339(header::text(header, "DATE-OBS")?)
            .map_err(|_| ImageError::BadKeyword("DATE-OBS"))?;
        let exposure_s = number_in(header, "EXPTIME", f64::MIN_POSITIVE..=MAX_EXPOSURE_S)?;

        let count = width * height;
        let Pixels::I16(stored) = file.get_data(&hdu).pixels() else {
            return Err(ImageError::UnsupportedPixels);
        };
        let pixels: Vec<u16> = stored
            .take(count)
            .map(|value| value.cast_unsigned() ^ 0x8000)
            .collect();
        if pixels.len() != count {
            return Err(ImageError::Truncated);
        }

        Ok(Self {
            width,
            height,
            pixels,
            site,
            start,
            exposure_s,
            wcs,
        })
    }
}

fn number_in(
    header: &FitsHeader,
    key: &'static str,
    range: RangeInclusive<f64>,
) -> Result<f64, ImageError> {
    let value = header::number(header, key)?;
    if range.contains(&value) {
        Ok(value)
    } else {
        Err(ImageError::BadKeyword(key))
    }
}

/// The width and height of a two-dimensional unsigned 16-bit image.
#[allow(clippy::float_cmp)] // These cards hold exact whole numbers.
fn dimensions(header: &FitsHeader) -> Result<(usize, usize), ImageError> {
    let card = |key| header::optional_number(header, key);
    let unsigned_16 = card("NAXIS")? == Some(2.0)
        && card("BITPIX")? == Some(16.0)
        && card("BZERO")? == Some(UNSIGNED_OFFSET)
        && card("BSCALE")?.is_none_or(|scale| scale == 1.0);
    if !unsigned_16 {
        return Err(ImageError::UnsupportedPixels);
    }

    let side = |key| match header.get(key) {
        Some(Value::Integer { value, .. }) => usize::try_from(*value)
            .ok()
            .filter(|side| (1..=MAX_SIDE).contains(side))
            .ok_or(ImageError::UnsupportedPixels),
        _ => Err(ImageError::UnsupportedPixels),
    };
    Ok((side("NAXIS1")?, side("NAXIS2")?))
}
